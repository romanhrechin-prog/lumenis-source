//! Резервна копія: уся папка даних в одному файлі .zip і повернення з нього.

use super::{files, schema_version, sync, Store, DATABASE, MIGRATIONS};
use crate::{Error, Result};
use chrono::{Datelike, Local, NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use rusqlite::{Connection, MAIN_DB};
use serde::Serialize;
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;
use zip::{DateTime, ZipArchive, ZipWriter};

type Archive = ZipArchive<BufReader<File>>;

/// Що лежить у резервній копії: щоб перед відновленням було видно, чи це потрібний файл.
#[derive(Debug, Clone, Serialize)]
pub struct Backup {
    pub created: Option<NaiveDateTime>,
    pub semesters: Vec<String>,
    pub subjects: i64,
    pub topics: i64,
    pub tasks: i64,
    pub notes: i64,
}

/// Розпакована й перевірена копія, яка чекає поруч із папкою даних. Якщо нею не
/// скористалися, зникає сама.
pub struct Unpacked {
    dir: PathBuf,
}

impl Drop for Unpacked {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn damaged(e: impl std::fmt::Display) -> Error {
    Error::new(format!("Файл копії пошкоджено: {e}"))
}

fn failed(what: &str, path: &Path, e: impl std::fmt::Display) -> Error {
    Error::new(format!("Не вдалося {what} {}: {e}", path.display()))
}

/// База, її журнали й копії старих версій бази. У резервну копію йде лише сама база.
pub(super) fn is_database(name: &str) -> bool {
    name.starts_with(DATABASE) || (name.starts_with("lumenis.v") && name.ends_with(".db"))
}

const UPDATE_COPIES: usize = 3;

/// `lumenis.v0.1.0.db`, на відміну від `lumenis.v5.db` — копії перед зміною будови бази.
fn is_update_copy(name: &str) -> bool {
    let version = name.strip_prefix("lumenis.v").and_then(|n| n.strip_suffix(".db"));
    version.is_some_and(|v| v.split('.').count() == 3 && v.split('.').all(|n| n.parse::<u32>().is_ok()))
}

impl Store {
    /// Зберігає всі дані у файл .zip. Наявний файл із такою назвою замінює лише тоді,
    /// коли нова копія вже готова й перевірена.
    pub fn export(&mut self, target: &Path) -> Result<Backup> {
        let root = self.root()?.canonicalize()?;
        let folder = target.parent().unwrap_or(Path::new(".")).canonicalize()?;
        if folder.starts_with(&root) {
            return Err(Error::new("Збережи копію поза папкою даних, найкраще на іншому диску або у хмарі."));
        }
        let name = target.file_name().unwrap_or_default().to_string_lossy();
        let unfinished = folder.join(format!(".{name}.part"));
        let result = self.write_archive(&root, &unfinished).and_then(|()| {
            let backup = inspect(&unfinished)?;
            fs::rename(&unfinished, target).map_err(|e| failed("зберегти", target, e))?;
            Ok(backup)
        });
        if result.is_err() {
            let _ = fs::remove_file(&unfinished);
        }
        result
    }

    /// Копія бази поруч із нею перед оновленням із версії `version`: якщо нова зіпсує дані
    /// або доведеться повернутися на стару. Лишаються три останні.
    pub fn keep_copy(&self, version: &str) -> Result<PathBuf> {
        let root = self.root()?;
        let target = root.join(format!("lumenis.v{version}.db"));
        // Недописана копія не повинна замінити попередню справну.
        let unfinished = root.join(format!("{DATABASE}.copy"));
        if unfinished.exists() {
            fs::remove_file(&unfinished)?;
        }
        self.db.execute("VACUUM INTO ?1", [unfinished.to_string_lossy()])?;
        fs::rename(&unfinished, &target).map_err(|e| failed("зберегти", &target, e))?;

        let mut copies = Vec::new();
        for entry in fs::read_dir(root)? {
            let entry = entry?;
            if is_update_copy(&entry.file_name().to_string_lossy()) {
                copies.push((entry.metadata()?.modified()?, entry.path()));
            }
        }
        copies.sort();
        for (_, old) in copies.iter().rev().skip(UPDATE_COPIES) {
            fs::remove_file(old)?;
        }
        Ok(target)
    }

    fn write_archive(&mut self, root: &Path, path: &Path) -> Result<()> {
        let file = File::create(path).map_err(|e| failed("створити", path, e))?;
        let mut zip = ZipWriter::new(BufWriter::new(file));
        let broken = |e: zip::result::ZipError| failed("записати", path, e);
        // Час бази в архіві — це час створення копії.
        zip.start_file(DATABASE, SimpleFileOptions::default().last_modified_time(stamp())).map_err(broken)?;
        zip.write_all(&self.db.serialize(MAIN_DB)?)?;
        add_folder(&mut zip, root, "")?;
        let file = zip.finish().map_err(broken)?.into_inner().map_err(|e| failed("записати", path, e))?;
        file.sync_all()?;
        Ok(())
    }

    /// Ставить розпаковану копію на місце папки даних. Нинішня папка лишається поруч під
    /// новою назвою, яку й повертає.
    pub fn restore(&mut self, copy: Unpacked) -> Result<PathBuf> {
        let root = self.root()?.canonicalize()?;
        let name = root.file_name().unwrap_or_default().to_string_lossy();
        let name = format!("{name} до відновлення {}", Local::now().format("%Y-%m-%d"));
        let old = files::free_folder(parent(&root)?, &name);
        // Фонові нагадування не повинні писати в базу, поки папки міняються місцями.
        self.db.execute_batch("BEGIN EXCLUSIVE")?;
        match swap(&root, &copy.dir, &old) {
            Ok(store) => {
                *self = store;
                Ok(old)
            }
            Err(e) => {
                self.db.execute_batch("ROLLBACK")?;
                Err(Error::new(format!("Не вдалося замінити папку даних, нинішні дані лишилися на місці. {e}")))
            }
        }
    }
}

fn swap(root: &Path, new: &Path, old: &Path) -> Result<Store> {
    fs::rename(root, old)?;
    let opened = fs::rename(new, root).map_err(Error::from).and_then(|()| {
        Store::open(&root.join(DATABASE)).inspect_err(|_| {
            let _ = fs::rename(root, new);
        })
    });
    if opened.is_err() {
        fs::rename(old, root)?;
    }
    opened
}

fn parent(root: &Path) -> Result<&Path> {
    root.parent().ok_or_else(|| Error::new("Папка даних не може бути цілим диском."))
}

fn stamp() -> DateTime {
    let now = Local::now().naive_local();
    let part = |n: u32| n as u8;
    DateTime::from_date_and_time(
        now.year() as u16,
        part(now.month()),
        part(now.day()),
        part(now.hour()),
        part(now.minute()),
        part(now.second()),
    )
    .unwrap_or_default()
}

/// Додає вміст папки; `prefix` — її шлях в архіві зі скісною рискою в кінці.
fn add_folder(zip: &mut ZipWriter<BufWriter<File>>, dir: &Path, prefix: &str) -> Result<()> {
    for entry in fs::read_dir(dir).map_err(|e| failed("прочитати", dir, e))? {
        let entry = entry?;
        let file_name = entry.file_name();
        let file_name = file_name.to_string_lossy();
        if prefix.is_empty() && (is_database(&file_name) || file_name == sync::FOLDER) {
            continue;
        }
        let path = entry.path();
        let name = format!("{prefix}{file_name}");
        let about = fs::metadata(&path).map_err(|e| failed("прочитати", &path, e))?;
        let options = SimpleFileOptions::default().last_modified_time(stamp());
        let add = |e: zip::result::ZipError| failed("додати до копії", &path, e);
        if about.is_dir() {
            zip.add_directory(name.as_str(), options).map_err(add)?;
            add_folder(zip, &path, &format!("{name}/"))?;
        } else {
            let mut file = File::open(&path).map_err(|e| failed("прочитати", &path, e))?;
            let large = about.len() >= u32::MAX as u64;
            zip.start_file(name.as_str(), options.large_file(large)).map_err(add)?;
            std::io::copy(&mut file, zip).map_err(|e| failed("додати до копії", &path, e))?;
        }
    }
    Ok(())
}

fn open_archive(path: &Path) -> Result<Archive> {
    let foreign = || Error::new("Це не резервна копія Lumenis. Вибери файл .zip, який зберіг Lumenis.");
    let file = File::open(path).map_err(|e| failed("відкрити", path, e))?;
    let archive = ZipArchive::new(BufReader::new(file)).map_err(|_| foreign())?;
    archive.index_for_name(DATABASE).ok_or_else(foreign)?;
    Ok(archive)
}

/// Не дає відкрити чужу або новішу базу.
pub(super) fn check_version(db: &Connection) -> Result<()> {
    match schema_version(db).map_err(damaged)? {
        0 => Err(damaged("у ньому немає даних Lumenis.")),
        version if version > MIGRATIONS.len() => {
            Err(Error::new("Цю копію зберегла новіша версія Lumenis. Спершу онови застосунок."))
        }
        _ => Ok(()),
    }
}

/// Читає, що є в резервній копії, нічого не змінюючи на диску.
pub fn inspect(path: &Path) -> Result<Backup> {
    let mut archive = open_archive(path)?;
    let mut entry = archive.by_name(DATABASE).map_err(damaged)?;
    let created = entry.last_modified().and_then(|t| {
        let date = NaiveDate::from_ymd_opt(t.year().into(), t.month().into(), t.day().into())?;
        Some(date.and_time(NaiveTime::from_hms_opt(t.hour().into(), t.minute().into(), t.second().into())?))
    });
    let mut bytes = Vec::new();
    entry.read_to_end(&mut bytes).map_err(damaged)?;
    let mut db = Connection::open_in_memory()?;
    db.deserialize_read_exact(MAIN_DB, bytes.as_slice(), bytes.len(), false).map_err(damaged)?;
    check_version(&db)?;
    // Копію зі старішої версії тут, у пам'яті, доводимо до нинішньої.
    let store = Store::prepare(db, None).map_err(damaged)?;
    let count = |table: &str| -> Result<i64> {
        Ok(store.db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))?)
    };
    Ok(Backup {
        created,
        semesters: store.semesters()?.into_iter().map(|s| s.name).collect(),
        subjects: count("subjects")?,
        topics: count("topics")?,
        tasks: count("tasks")?,
        notes: count("notes")?,
    })
}

/// Розпаковує копію поруч із папкою даних `root` і перевіряє її. Самі дані не чіпає.
pub fn unpack(path: &Path, root: &Path) -> Result<Unpacked> {
    let mut archive = open_archive(path)?;
    let root = root.canonicalize()?;
    let name = root.file_name().unwrap_or_default().to_string_lossy();
    let dir = parent(&root)?.join(format!(".{name}-відновлення"));
    if dir.exists() {
        // Лишилося від відновлення, яке перервали.
        fs::remove_dir_all(&dir)?;
    }
    fs::create_dir(&dir).map_err(|e| failed("створити", &dir, e))?;
    let copy = Unpacked { dir };
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(damaged)?;
        let name = entry.enclosed_name().ok_or_else(|| damaged("неправильна назва файлу."))?;
        let top = name.to_string_lossy();
        if top != DATABASE && is_database(&top) {
            continue;
        }
        let target = copy.dir.join(&name);
        if entry.is_dir() {
            fs::create_dir_all(&target)?;
            continue;
        }
        if let Some(folder) = target.parent() {
            fs::create_dir_all(folder)?;
        }
        let mut file = File::create(&target).map_err(|e| failed("створити", &target, e))?;
        std::io::copy(&mut entry, &mut file)
            .map_err(|e| Error::new(format!("Не вдалося розпакувати «{}»: {e}", name.display())))?;
    }
    let database = copy.dir.join(DATABASE);
    let db = Connection::open(&database)?;
    check_version(&db)?;
    let state: String = db.query_row("PRAGMA quick_check(1)", [], |r| r.get(0)).map_err(damaged)?;
    if state != "ok" {
        return Err(damaged(state));
    }
    drop(db);
    Store::open(&database).map_err(damaged)?;
    Ok(copy)
}
