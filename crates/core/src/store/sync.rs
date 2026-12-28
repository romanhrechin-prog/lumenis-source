//! Дані на диску з погляду синхронізації: що в них є, чи вони змінилися і як замінити їх
//! на отримані. Сам обмін із Google Drive живе в [`crate::drive`].

use super::{backup, files, schema_version, Store, DATABASE, MIGRATIONS};
use crate::{Error, Result};
use rusqlite::{params, Connection, OptionalExtension, MAIN_DB};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

/// Службова папка синхронізації в папці даних. У резервну копію й на Drive не йде.
pub(super) const FOLDER: &str = ".sync";
const STATE: &str = "state.json";
const CACHE: &str = "cache.json";
const PLAN: &str = "apply.json";

/// Те, що стосується лише цього комп'ютера або змінюється саме собою. Через нього дані не
/// вважаються зміненими.
const LOCAL_COLUMNS: &[(&str, &str)] = &[
    ("semesters", "active"),
    ("tasks", "notified"),
    ("tasks", "seen"),
    ("subjects", "updated_at"),
    ("topics", "updated_at"),
    ("notes", "updated_at"),
    ("notes", "created_at"),
];
/// Таблиці, які платформа оновлює сама: посилання на онлайн-заняття (з версії 0.4.0).
const LOCAL_TABLES: &[&str] = &["rooms"];
const TIMER: &str = "timer";
const MOODLE: &str = "moodle";
/// Частини запису `moodle`, які в кожного комп'ютера свої: ключ доступу лежить у його сховищі.
const LOCAL_MOODLE: [&str; 2] = ["checked", "signed_out"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileInfo {
    pub sha: String,
    pub size: u64,
}

/// Скільки чого в даних: щоб було з чого вибрати одну з двох версій.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Contents {
    pub semesters: Vec<String>,
    pub subjects: i64,
    pub topics: i64,
    pub tasks: i64,
    pub notes: i64,
}

/// Стан даних у певну мить.
#[derive(Debug, Clone)]
pub struct Scan {
    /// Шлях відносно папки даних, завжди зі скісною рискою `/`.
    pub files: BTreeMap<String, FileInfo>,
    /// Відбиток бази й файлів: однаковий, якщо дані однакові.
    pub content: String,
    pub contents: Contents,
}

/// Версія даних на Drive.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub format: u32,
    /// Скільки разів кожен комп'ютер відправляв дані. З двох версій новіша та, у якій жодне
    /// число не менше; якщо такої немає, дані змінювали незалежно.
    pub clock: BTreeMap<String, u64>,
    /// Назва комп'ютера, з якого відправлено.
    pub device: String,
    /// Секунди Unix.
    pub saved_at: i64,
    /// Номер будови бази.
    pub schema: usize,
    pub content: String,
    pub contents: Contents,
    pub database: FileInfo,
    pub files: BTreeMap<String, FileInfo>,
}

/// На якій версії з Drive ґрунтуються дані в цій папці.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SyncState {
    pub clock: BTreeMap<String, u64>,
    pub version: String,
    pub content: String,
    /// Коли востаннє перевіряли, чи на Drive є всі файли. Секунди Unix.
    pub tidied: i64,
}

#[derive(Serialize, Deserialize)]
struct Cached {
    sha: String,
    size: u64,
    changed: Duration,
}
type Cache = BTreeMap<String, Cached>;

/// Версія з Drive, для якої на диску вже є все потрібне.
pub struct Incoming {
    pub manifest: Manifest,
    pub version: String,
}

#[derive(Serialize, Deserialize)]
struct Plan {
    manifest: Manifest,
    state: SyncState,
}

fn hex(bytes: impl AsRef<[u8]>) -> String {
    bytes.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

pub fn hash_file(path: &Path) -> Result<FileInfo> {
    let mut file = File::open(path)?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 1 << 16];
    let mut size = 0;
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            return Ok(FileInfo { sha: hex(hash.finalize()), size });
        }
        size += read as u64;
        hash.update(&buffer[..read]);
    }
}

/// Пише JSON так, щоб збій посеред запису не зіпсував попередній файл.
fn save(path: &Path, value: &impl Serialize) -> Result<()> {
    let temporary = path.with_extension("tmp");
    let file = File::create(&temporary)?;
    serde_json::to_writer(&file, value)?;
    file.sync_all()?;
    fs::rename(temporary, path)?;
    Ok(())
}

fn load<T: Default + serde::de::DeserializeOwned>(path: &Path) -> T {
    fs::read(path).ok().and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default()
}

/// Файли, які синхронізуються. «Видалене» й копії баз у кожного комп'ютера свої.
fn list(dir: &Path, prefix: &str, found: &mut Vec<(String, fs::Metadata)>) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let top = prefix.is_empty();
        if top && (backup::is_database(name) || name == FOLDER || name == files::TRASH) || name.ends_with(".md.tmp") {
            continue;
        }
        // Файл могли прибрати просто зараз. Посилання на інші папки не чіпаємо.
        let Ok(about) = entry.metadata() else { continue };
        let path = format!("{prefix}{name}");
        if about.is_dir() {
            list(&entry.path(), &format!("{path}/"), found)?;
        } else if about.is_file() {
            found.push((path, about));
        }
    }
    Ok(())
}

/// Відбитки всіх файлів. Незмінені з минулого разу файли не перечитує.
pub fn scan_files(root: &Path) -> Result<BTreeMap<String, FileInfo>> {
    let service = root.join(FOLDER);
    fs::create_dir_all(&service)?;
    let mut old: Cache = load(&service.join(CACHE));
    let mut found = Vec::new();
    list(root, "", &mut found)?;
    let mut cache = Cache::new();
    let mut fresh = old.len() != found.len();
    for (path, about) in found {
        let changed = about.modified()?.duration_since(UNIX_EPOCH).unwrap_or_default();
        let known = old.remove(&path).filter(|c| c.size == about.len() && c.changed == changed);
        let cached = match known {
            Some(cached) => cached,
            None => {
                fresh = true;
                let info = hash_file(&root.join(&path))?;
                Cached { sha: info.sha, size: info.size, changed }
            }
        };
        cache.insert(path, cached);
    }
    if fresh {
        save(&service.join(CACHE), &cache)?;
    }
    Ok(cache.into_iter().map(|(path, c)| (path, FileInfo { sha: c.sha, size: c.size })).collect())
}

/// Шляхи приходять із мережі: вони не повинні вивести за межі папки даних.
fn check_path(path: &str) -> Result<()> {
    let plain = Path::new(path).components().all(|c| matches!(c, Component::Normal(_)));
    let top = path.split('/').next().unwrap_or_default();
    let reserved = backup::is_database(top) || top == FOLDER || top == files::TRASH;
    if path.is_empty() || !plain || reserved || path.contains('\\') {
        return Err(Error::new(format!("Неправильна назва файлу на Google Drive: {path}")));
    }
    Ok(())
}

fn check_sha(sha: &str) -> Result<()> {
    if sha.len() != 64 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Error::new("Опис даних на Google Drive пошкоджено."));
    }
    Ok(())
}

impl Manifest {
    pub fn check(&self) -> Result<()> {
        if self.format != 1 || self.schema > MIGRATIONS.len() {
            return Err(Error::new(
                "На Google Drive лежать дані з новішої версії Lumenis. Онови Lumenis на цьому комп'ютері.",
            ));
        }
        check_sha(&self.database.sha)?;
        for (path, info) in &self.files {
            check_path(path)?;
            check_sha(&info.sha)?;
        }
        Ok(())
    }
}

/// Відбиток бази. Порожні й типові значення пропускаються, тож нова версія Lumenis, яка лише
/// додала колонку або таблицю, не робить дані зміненими.
fn print_database(db: &Connection, hash: &mut Sha256) -> Result<()> {
    let names = |sql: &str| -> Result<Vec<String>> {
        Ok(db.prepare(sql)?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
    };
    for table in names("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name")? {
        if table == "settings" || LOCAL_TABLES.contains(&table.as_str()) {
            continue;
        }
        let mut columns: Vec<(String, String)> = db
            .prepare("SELECT name, coalesce(dflt_value, 'NULL') FROM pragma_table_info(?1)")?
            .query_map([&table], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        columns.retain(|(name, _)| !LOCAL_COLUMNS.contains(&(table.as_str(), name.as_str())));
        columns.sort();
        let list = columns.iter().map(|(name, _)| format!("quote(\"{name}\")")).collect::<Vec<_>>().join(", ");
        let mut rows = db
            .prepare(&format!("SELECT {list} FROM \"{table}\""))?
            .query_map([], |r| {
                let mut row = String::new();
                for (index, (name, default)) in columns.iter().enumerate() {
                    let value: String = r.get(index)?;
                    if value != *default {
                        row += &format!("{name}={value}\n");
                    }
                }
                Ok(row)
            })?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        // Порядок рядків у файлі бази нічого не означає.
        rows.sort();
        for row in rows {
            hash.update(format!("[{table}]\n{row}"));
        }
    }
    for (key, value) in settings(db)? {
        hash.update(format!("[settings]\n{key}={value}\n"));
    }
    Ok(())
}

/// Спільні для всіх комп'ютерів налаштування.
fn settings(db: &Connection) -> Result<Vec<(String, String)>> {
    let mut query = db.prepare("SELECT key, value FROM settings WHERE key <> ?1 ORDER BY key")?;
    let rows = query.query_map([TIMER], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let mut all: Vec<(String, String)> = rows.collect::<rusqlite::Result<_>>()?;
    for (key, value) in &mut all {
        if key == MOODLE {
            *value = shared_moodle(value)?;
        }
    }
    Ok(all)
}

fn shared_moodle(value: &str) -> Result<String> {
    let mut moodle: serde_json::Map<String, serde_json::Value> = serde_json::from_str(value)?;
    for field in LOCAL_MOODLE {
        moodle.remove(field);
    }
    Ok(serde_json::to_string(&moodle)?)
}

fn setting(db: &Connection, key: &str) -> Result<Option<String>> {
    Ok(db.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).optional()?)
}

/// Те в базі, що належить цьому комп'ютеру й має пережити заміну бази.
struct Own {
    timer: Option<String>,
    moodle: Option<String>,
    semester: Option<(i64, String)>,
    /// Завдання → нагадування, про які тут уже повідомлено.
    reminded: Vec<(i64, String, Option<String>, Option<String>)>,
}

impl Own {
    fn read(db: &Connection) -> Result<Self> {
        let mut query = db.prepare(
            "SELECT id, title, notified, seen FROM tasks WHERE notified IS NOT NULL OR seen IS NOT NULL",
        )?;
        let reminded = query.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
        Ok(Self {
            timer: setting(db, TIMER)?,
            moodle: setting(db, MOODLE)?,
            semester: db
                .query_row("SELECT id, name FROM semesters WHERE active", [], |r| Ok((r.get(0)?, r.get(1)?)))
                .optional()?,
            reminded: reminded.collect::<rusqlite::Result<_>>()?,
        })
    }

    fn write(&self, db: &mut Connection) -> Result<()> {
        let tx = db.transaction()?;
        tx.execute("DELETE FROM settings WHERE key = ?1", [TIMER])?;
        if let Some(timer) = &self.timer {
            tx.execute("INSERT INTO settings (key, value) VALUES (?1, ?2)", params![TIMER, timer])?;
        }
        if let Some(incoming) = setting(&tx, MOODLE)? {
            let mut moodle: serde_json::Map<String, serde_json::Value> = serde_json::from_str(&incoming)?;
            let own: serde_json::Map<String, serde_json::Value> =
                self.moodle.as_deref().map(serde_json::from_str).transpose()?.unwrap_or_default();
            let same = own.get("site") == moodle.get("site") && own.get("account") == moodle.get("account");
            for field in LOCAL_MOODLE {
                match own.get(field).filter(|_| same) {
                    Some(value) => moodle.insert(field.into(), value.clone()),
                    None => moodle.remove(field),
                };
            }
            tx.execute("UPDATE settings SET value = ?2 WHERE key = ?1", params![MOODLE, serde_json::to_string(&moodle)?])?;
        }
        if let Some((id, name)) = &self.semester {
            let exists = "(SELECT 1 FROM semesters WHERE id = ?1 AND name = ?2)";
            tx.execute(&format!("UPDATE semesters SET active = (id = ?1) WHERE EXISTS {exists}"), params![id, name])?;
        }
        for (id, title, notified, seen) in &self.reminded {
            // Моменти записані так, що пізніший більший і як текст.
            tx.execute(
                "UPDATE tasks SET notified = nullif(max(coalesce(notified, ''), coalesce(?3, '')), ''),
                                  seen = nullif(max(coalesce(seen, ''), coalesce(?4, '')), '')
                 WHERE id = ?1 AND title = ?2",
                params![id, title, notified, seen],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
}

impl Store {
    /// Службова папка синхронізації.
    pub fn sync_folder(&self) -> Result<PathBuf> {
        let folder = self.root()?.join(FOLDER);
        fs::create_dir_all(&folder)?;
        Ok(folder)
    }

    /// Порожня підпапка для тимчасових файлів синхронізації.
    pub fn sync_work(&self, name: &str) -> Result<PathBuf> {
        let folder = self.sync_folder()?.join(name);
        if folder.exists() {
            fs::remove_dir_all(&folder)?;
        }
        fs::create_dir_all(&folder)?;
        Ok(folder)
    }

    pub fn data_folder(&self) -> Result<PathBuf> {
        Ok(self.root()?.to_path_buf())
    }

    pub fn sync_state(&self) -> Result<SyncState> {
        Ok(load(&self.root()?.join(FOLDER).join(STATE)))
    }

    pub fn save_sync_state(&self, state: &SyncState) -> Result<()> {
        save(&self.sync_folder()?.join(STATE), state)
    }

    pub fn scan(&self) -> Result<Scan> {
        let files = scan_files(self.root()?)?;
        let mut hash = Sha256::new();
        print_database(&self.db, &mut hash)?;
        for (path, info) in &files {
            hash.update(format!("[file]\n{path}\n{}\n", info.sha));
        }
        Ok(Scan { files, content: hex(hash.finalize()), contents: self.contents()? })
    }

    pub fn contents(&self) -> Result<Contents> {
        let count = |table: &str| -> Result<i64> {
            Ok(self.db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))?)
        };
        Ok(Contents {
            semesters: self.semesters()?.into_iter().map(|s| s.name).collect(),
            subjects: count("subjects")?,
            topics: count("topics")?,
            tasks: count("tasks")?,
            notes: count("notes")?,
        })
    }

    pub fn schema(&self) -> usize {
        MIGRATIONS.len()
    }

    /// Копія бази для відправлення, без того, що стосується лише цього комп'ютера.
    pub fn copy_database(&self, target: &Path) -> Result<FileInfo> {
        self.db.execute("VACUUM INTO ?1", [target.to_string_lossy()])?;
        let copy = Connection::open(target)?;
        copy.execute("DELETE FROM settings WHERE key = ?1", [TIMER])?;
        if let Some(moodle) = setting(&copy, MOODLE)? {
            copy.execute("UPDATE settings SET value = ?2 WHERE key = ?1", params![MOODLE, shared_moodle(&moodle)?])?;
        }
        copy.close().map_err(|(_, e)| e)?;
        hash_file(target)
    }

    /// Замінює дані отриманими. Усе потрібне вже лежить у папці `in` під назвами-відбитками.
    /// Якщо роботу перервати, її закінчить [`Store::finish_sync`] під час наступного запуску.
    pub fn receive(&mut self, incoming: Incoming) -> Result<()> {
        let Incoming { manifest, version } = incoming;
        manifest.check()?;
        let folder = self.sync_folder()?;
        // База зі старішої версії Lumenis тут, до заміни, стає нинішньою.
        let database = folder.join("in").join(&manifest.database.sha);
        let db = Connection::open(&database)?;
        backup::check_version(&db)?;
        let state: String = db.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
        if state != "ok" {
            return Err(Error::new("База на Google Drive пошкоджена. Дані на цьому комп'ютері не змінено."));
        }
        drop(Store::prepare(db, None)?);
        let state = SyncState { clock: manifest.clock.clone(), version, content: String::new(), ..self.sync_state()? };
        save(&folder.join(PLAN), &Plan { manifest, state })?;
        self.finish_sync()
    }

    /// Доводить до кінця заміну даних, якщо її почато. Повторювати безпечно.
    pub fn finish_sync(&mut self) -> Result<()> {
        let root = self.root()?.to_path_buf();
        let folder = root.join(FOLDER);
        let plan = folder.join(PLAN);
        if !plan.exists() {
            return Ok(());
        }
        let Plan { manifest, mut state } = serde_json::from_slice(&fs::read(&plan)?)?;
        let ready = folder.join("in");
        let own = Own::read(&self.db)?;
        self.place_files(&root, &ready, &manifest)?;
        // SQLite замінює вміст бази однією транзакцією, тож файл лишається цілим і після збою.
        self.db.restore(MAIN_DB, ready.join(&manifest.database.sha), None::<fn(rusqlite::backup::Progress)>)?;
        debug_assert_eq!(schema_version(&self.db)?, MIGRATIONS.len());
        own.write(&mut self.db)?;
        state.content = self.scan()?.content;
        self.save_sync_state(&state)?;
        fs::remove_file(&plan)?;
        let _ = fs::remove_dir_all(&ready);
        Ok(())
    }

    fn place_files(&self, root: &Path, ready: &Path, manifest: &Manifest) -> Result<()> {
        let present = scan_files(root)?;
        let kept: BTreeSet<&str> = manifest.files.values().map(|f| f.sha.as_str()).collect();
        for (path, info) in &present {
            if manifest.files.contains_key(path) {
                continue;
            }
            let file = root.join(path);
            // Перенесене чи перейменоване лежить у новому місці, тож у «Видалене» йде лише решта.
            if kept.contains(info.sha.as_str()) {
                fs::remove_file(&file)?;
            } else {
                files::discard(root, &file)?;
            }
            for dir in file.ancestors().skip(1).take_while(|d| *d != root) {
                if fs::remove_dir(dir).is_err() {
                    break;
                }
            }
        }
        for (path, info) in &manifest.files {
            if present.get(path).is_some_and(|p| p.sha == info.sha) {
                continue;
            }
            let target = root.join(path);
            if let Some(dir) = target.parent() {
                fs::create_dir_all(dir)?;
            }
            let temporary = ready.join("next");
            fs::copy(ready.join(&info.sha), &temporary)?;
            fs::rename(&temporary, &target)?;
        }
        Ok(())
    }

    /// Складає отриману версію в окремий файл `.zip`, який уміє відкрити «Відновити з копії».
    pub fn export_received(&self, manifest: &Manifest, target: &Path) -> Result<()> {
        let ready = self.sync_folder()?.join("in");
        let other = self.sync_work("other")?;
        for (path, info) in &manifest.files {
            let file = other.join(path);
            if let Some(dir) = file.parent() {
                fs::create_dir_all(dir)?;
            }
            let source = ready.join(&info.sha);
            fs::hard_link(&source, &file).or_else(|_| fs::copy(&source, &file).map(drop))?;
        }
        fs::copy(ready.join(&manifest.database.sha), other.join(DATABASE))?;
        let exported = Store::open(&other.join(DATABASE)).and_then(|mut store| store.export(target).map(drop));
        let _ = fs::remove_dir_all(&other);
        exported
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_cannot_leave_the_data_folder() {
        for good in ["Нотатки/план.md", "Семестр 3/Bazy/1. Tabele/a.pdf"] {
            assert!(check_path(good).is_ok(), "{good}");
        }
        for bad in ["", "../a", "/etc/a", "a/../../b", "lumenis.db", "lumenis.db-wal", ".sync/state.json", "Видалене/a", "a\\b"] {
            assert!(check_path(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn new_empty_column_does_not_change_the_print() {
        let print = |db: &Connection| {
            let mut hash = Sha256::new();
            print_database(db, &mut hash).unwrap();
            hex(hash.finalize())
        };
        let store = Store::in_memory().unwrap();
        let add = "INSERT INTO semesters (name, start_date, end_date) VALUES ('3', '2026-10-01', '2027-02-15')";
        store.db.execute(add, []).unwrap();
        let before = print(&store.db);
        store.db.execute_batch("UPDATE semesters SET active = 1; INSERT INTO settings VALUES ('timer', '{}')").unwrap();
        store.db.execute_batch("ALTER TABLE semesters ADD COLUMN extra TEXT NOT NULL DEFAULT ''; CREATE TABLE later (id INTEGER)").unwrap();
        store.db.execute_batch("PRAGMA foreign_keys = OFF; INSERT INTO rooms (subject_id, name, url) VALUES (1, 'A', 'https://example.com')").unwrap();
        assert_eq!(print(&store.db), before);
        store.db.execute("UPDATE semesters SET extra = 'a'", []).unwrap();
        assert_ne!(print(&store.db), before);
    }
}
