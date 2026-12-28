//! Рішення, що робити з даними на цьому комп'ютері й на Drive.
//!
//! На Drive лежать файли, названі за вмістом, і версії: описи `.json`, з яких файлів складаються
//! дані. Нова версія посилається на попередню. Якщо два комп'ютери одночасно продовжили ту саму
//! версію, перемагає та, що з'явилася раніше, а другий комп'ютер питає користувача.

use super::client::{Drive, Entry, Fault, Reply};
use crate::store::{scan_files, Contents, FileInfo, Incoming, Manifest, Scan, Store, SyncState};
use chrono::{Local, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};

/// Скільки останніх версій тримати на Drive.
const VERSIONS: usize = 5;
/// Скільки файлів передавати одночасно.
const PARALLEL: usize = 4;
const DAY: i64 = 24 * 3600;
/// Скільки разів почати знову, якщо дані змінилися посеред роботи.
const ATTEMPTS: usize = 4;

/// Цей комп'ютер.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Device {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Progress {
    pub sending: bool,
    /// Байти.
    pub done: u64,
    pub total: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    /// Дані на цьому комп'ютері.
    Here,
    Drive,
}

/// Дані змінено незалежно тут і на іншому комп'ютері.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Conflict {
    /// Версія на Drive, про яку йдеться.
    pub version: String,
    /// Комп'ютер, з якого її відправлено, і коли, секунди Unix.
    pub device: String,
    pub saved_at: i64,
    pub drive: Contents,
    pub here: Contents,
    /// Ці дані ще ніколи не синхронізувалися.
    pub first: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Outcome {
    /// Скрізь однаково.
    Same,
    Sent,
    /// `copy` — файл із даними, які поступилися місцем.
    Received { copy: Option<PathBuf> },
    /// Лишилися дані цього комп'ютера, а версія з Drive збережена у файл `copy`.
    Kept { copy: PathBuf },
    Conflict(Conflict),
}

/// Папки Lumenis на Drive.
struct Folders {
    versions: String,
    files: String,
}

/// Дані змінилися, поки їх передавали: треба почати знову.
enum Step<T> {
    Done(T),
    Again,
}

pub struct Sync<'a> {
    pub drive: &'a Drive,
    pub store: &'a Mutex<Store>,
    pub device: &'a Device,
    /// Перевірити й файли на Drive, не чекаючи на щоденну перевірку.
    pub thorough: bool,
    pub progress: &'a (dyn Fn(Progress) + std::marker::Sync),
}

/// Чи має `new` усе, що було в `old`.
fn includes(new: &BTreeMap<String, u64>, old: &BTreeMap<String, u64>) -> bool {
    old.iter().all(|(device, count)| new.get(device).is_some_and(|n| n >= count))
}

/// Ланцюжок версій від найстарішої до нинішньої. `all` упорядковано за часом створення.
fn chain(all: &[Entry]) -> Vec<&Entry> {
    let parent = |e: &Entry| e.properties.get("parent").cloned().unwrap_or_default();
    let present: BTreeSet<&str> = all.iter().map(|e| e.id.as_str()).collect();
    let mut found: Vec<&Entry> = Vec::new();
    let mut next = all.iter().find(|e| !present.contains(parent(e).as_str()));
    while let Some(entry) = next {
        found.push(entry);
        next = all.iter().find(|e| parent(e) == entry.id && !found.iter().any(|f| f.id == e.id));
    }
    found
}

impl Sync<'_> {
    fn store(&self) -> MutexGuard<'_, Store> {
        self.store.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn scan(&self) -> Reply<Scan> {
        // Перший раз відбитки рахуються довго, тож спершу без замка: вікно тим часом працює.
        let root = self.store().data_folder()?;
        scan_files(&root)?;
        Ok(self.store().scan()?)
    }

    fn folders(&self) -> Reply<Folders> {
        let versions = self.drive.folder("root", "Lumenis", None)?;
        let files = self.drive.folder("files", "files", Some(&versions))?;
        Ok(Folders { versions, files })
    }

    fn versions(&self, folders: &Folders) -> Reply<Vec<Entry>> {
        let mut all = self.drive.list(&folders.versions)?;
        all.retain(|e| e.properties.get("lumenis").is_some_and(|role| role == "version"));
        Ok(all)
    }

    fn manifest(&self, id: &str) -> Reply<Manifest> {
        serde_json::from_value(self.drive.read(id)?)
            .map_err(|_| Fault::Other("Опис даних на Google Drive пошкоджено.".into()))
    }

    /// Порівнює дані й робить те, що треба. `choice` — що вибрав користувач і про яку версію.
    pub fn run(&self, choice: Option<(Side, &str)>) -> Reply<Outcome> {
        for _ in 0..ATTEMPTS {
            if let Step::Done(outcome) = self.attempt(choice)? {
                return Ok(outcome);
            }
        }
        Err(Fault::Offline("дані саме змінюються".into()))
    }

    fn attempt(&self, choice: Option<(Side, &str)>) -> Reply<Step<Outcome>> {
        let here = self.scan()?;
        let state = self.store().sync_state()?;
        let folders = self.folders()?;
        let all = self.versions(&folders)?;
        let nothing = |contents: &Contents, files: &BTreeMap<String, FileInfo>| contents.semesters.is_empty() && files.is_empty();
        let Some(head) = chain(&all).last().map(|e| e.id.clone()) else {
            if nothing(&here.contents, &here.files) {
                return Ok(Step::Done(Outcome::Same));
            }
            // Порожньо буває й тоді, коли папку на Drive видалили.
            return self.send(&folders, None, &state.clock, &here, Outcome::Sent);
        };
        let changed = here.content != state.content;
        if head == state.version {
            if changed {
                return self.send(&folders, Some(&head), &state.clock, &here, Outcome::Sent);
            }
            if !self.tidy(&folders, &state, &here)? {
                return self.send(&folders, Some(&head), &state.clock, &here, Outcome::Sent);
            }
            return Ok(Step::Done(Outcome::Same));
        }

        let there = self.manifest(&head)?;
        there.check()?;
        let first = state.version.is_empty();
        if there.content == here.content {
            let state = SyncState { clock: there.clock, version: head, content: here.content, ..state };
            self.store().save_sync_state(&state)?;
            return Ok(Step::Done(Outcome::Same));
        }
        if !first && includes(&state.clock, &there.clock) {
            // Google ще не показує нашої останньої версії, або її прибрали вручну.
            return self.send(&folders, Some(&head), &state.clock, &here, Outcome::Sent);
        }
        if first && nothing(&there.contents, &there.files) {
            return self.send(&folders, Some(&head), &there.clock, &here, Outcome::Sent);
        }
        let follows = !first && !changed && includes(&there.clock, &state.clock);
        if follows || first && nothing(&here.contents, &here.files) {
            return self.receive(&folders, &head, there, &here, false);
        }
        match choice {
            Some((Side::Drive, version)) if version == head => self.receive(&folders, &head, there, &here, true),
            Some((Side::Here, version)) if version == head => {
                // Для копії потрібні всі файли тієї версії, а не лише інші.
                self.fetch(&folders, &there, &Scan { files: BTreeMap::new(), ..here.clone() }, &here)?;
                let copy = self.copy_name()?;
                let root = self.store().data_folder()?;
                // Окреме з'єднання, щоб вікно тим часом не завмирало.
                let store = Store::open_current(&root.join("lumenis.db"))?;
                let store = store.ok_or_else(|| Fault::Other("Не знайдено базу даних.".into()))?;
                store.export_received(&there, &copy)?;
                self.store().sync_work("in")?;
                let mut clock = there.clock;
                for (device, count) in &state.clock {
                    let known = clock.entry(device.clone()).or_default();
                    *known = (*known).max(*count);
                }
                self.send(&folders, Some(&head), &clock, &here, Outcome::Kept { copy })
            }
            _ => Ok(Step::Done(Outcome::Conflict(Conflict {
                version: head,
                device: there.device,
                saved_at: there.saved_at,
                drive: there.contents,
                here: here.contents,
                first,
            }))),
        }
    }

    /// Файл поруч із папкою даних для версії, яку не вибрали.
    fn copy_name(&self) -> Reply<PathBuf> {
        let root = self.store().data_folder()?.canonicalize()?;
        let name = root.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let parent = root.parent().ok_or_else(|| Fault::Other("Папка даних не може бути цілим диском.".into()))?;
        let name = format!("{name} інша версія {}", Local::now().format("%Y-%m-%d %H-%M-%S"));
        Ok(parent.join(format!("{name}.zip")))
    }

    // ---- Відправлення ----

    fn send(&self, folders: &Folders, parent: Option<&str>, clock: &BTreeMap<String, u64>, here: &Scan, done: Outcome) -> Reply<Step<Outcome>> {
        let (root, database_path, database) = {
            let store = self.store();
            let work = store.sync_work("out")?;
            // База й файли мають бути з однієї миті.
            if store.scan()?.content != here.content {
                return Ok(Step::Again);
            }
            let path = work.join("lumenis.db");
            let info = store.copy_database(&path)?;
            (store.data_folder()?, path, info)
        };
        let mut wanted: BTreeMap<String, (PathBuf, FileInfo)> = here
            .files
            .iter()
            .map(|(path, info)| (info.sha.clone(), (root.join(path), info.clone())))
            .collect();
        wanted.insert(database.sha.clone(), (database_path, database.clone()));
        if !self.upload(folders, &wanted)? {
            return Ok(Step::Again);
        }

        let mut clock = clock.clone();
        *clock.entry(self.device.id.clone()).or_default() += 1;
        let schema = self.store().schema();
        let manifest = Manifest {
            format: 1,
            clock: clock.clone(),
            device: self.device.name.clone(),
            saved_at: Utc::now().timestamp(),
            schema,
            content: here.content.clone(),
            contents: here.contents.clone(),
            database,
            files: here.files.clone(),
        };
        let path = root.join(".sync/out/version.json");
        std::fs::write(&path, serde_json::to_vec(&manifest).map_err(crate::Error::from)?)?;
        let name = format!("{} {}.json", Local::now().format("%Y-%m-%d %H-%M-%S"), self.device.name);
        let properties = json!({"lumenis": "version", "parent": parent.unwrap_or_default()});
        let mine = self.drive.upload(&folders.versions, &name, properties, &path)?;

        let all = self.versions(folders)?;
        let line = chain(&all);
        // Інший комп'ютер устиг раніше. Свою версію прибираємо й дивимося на дані знову.
        if all.iter().any(|e| e.id == mine.id) && line.last().is_none_or(|e| e.id != mine.id) {
            self.drive.delete(&mine.id)?;
            return Ok(Step::Again);
        }
        // Поки файли надсилалися, інший комп'ютер міг прибрати ті, що здавалися зайвими.
        self.upload(folders, &wanted)?;
        {
            let store = self.store();
            let state = SyncState { clock, version: mine.id.clone(), content: here.content.clone(), ..store.sync_state()? };
            store.save_sync_state(&state)?;
            store.sync_work("out")?;
        }
        self.trim(&all, &mine.id);
        Ok(Step::Done(done))
    }

    /// Надсилає файли, яких на Drive ще немає. `false` — файл змінився або зник посеред роботи.
    fn upload(&self, folders: &Folders, wanted: &BTreeMap<String, (PathBuf, FileInfo)>) -> Reply<bool> {
        let present: BTreeSet<String> = self.drive.list(&folders.files)?.into_iter().map(|e| e.sha).collect();
        let missing: Vec<_> = wanted.values().filter(|(_, info)| !present.contains(&info.sha)).collect();
        let total = missing.iter().map(|(_, info)| info.size).sum();
        let changed = AtomicUsize::new(0);
        self.each(true, total, &missing, |(path, info)| {
            if !path.exists() {
                changed.fetch_add(1, Ordering::Relaxed);
                return Ok(info.size);
            }
            // Назва лише для людини, яка зазирне в папку; шукає Lumenis за вмістом.
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let sent = self.drive.upload(&folders.files, &name, json!({"lumenis": "file"}), path)?;
            if sent.sha != info.sha {
                self.drive.delete(&sent.id)?;
                changed.fetch_add(1, Ordering::Relaxed);
            }
            Ok(info.size)
        })?;
        Ok(changed.into_inner() == 0)
    }

    /// Виконує `work` для кожного елемента кількома потоками. Перша помилка зупиняє решту.
    fn each<T: std::marker::Sync>(
        &self,
        sending: bool,
        total: u64,
        items: &[T],
        work: impl Fn(&T) -> Reply<u64> + std::marker::Sync,
    ) -> Reply<()> {
        let next = AtomicUsize::new(0);
        let done = AtomicU64::new(0);
        let failed = Mutex::new(None);
        std::thread::scope(|scope| {
            for _ in 0..PARALLEL.min(items.len()) {
                scope.spawn(|| {
                    while let Some(item) = items.get(next.fetch_add(1, Ordering::Relaxed)) {
                        match work(item) {
                            Ok(size) => {
                                let done = done.fetch_add(size, Ordering::Relaxed) + size;
                                (self.progress)(Progress { sending, done, total });
                            }
                            Err(e) => {
                                next.store(items.len(), Ordering::Relaxed);
                                failed.lock().unwrap().get_or_insert(e);
                            }
                        }
                    }
                });
            }
        });
        failed.into_inner().unwrap().map_or(Ok(()), Err)
    }

    // ---- Отримання ----

    /// Збирає в папці `in` усе, чого бракує в `have`, під назвами-відбитками. Те, що вже є на
    /// диску під іншою назвою, копіює.
    fn fetch(&self, folders: &Folders, there: &Manifest, have: &Scan, local: &Scan) -> Reply<()> {
        let (root, ready) = {
            let store = self.store();
            (store.data_folder()?, store.sync_work("in")?)
        };
        let on_disk: HashMap<&str, &String> = local.files.iter().map(|(path, info)| (info.sha.as_str(), path)).collect();
        let mut needed: BTreeMap<&str, &FileInfo> = BTreeMap::from([(there.database.sha.as_str(), &there.database)]);
        for (path, info) in &there.files {
            if have.files.get(path) != Some(info) {
                needed.insert(&info.sha, info);
            }
        }
        let mut remote = Vec::new();
        for (sha, info) in needed {
            let copied = on_disk.get(sha).is_some_and(|path| {
                let target = ready.join(sha);
                std::fs::copy(root.join(path), &target).is_ok() && matches(&target, info)
            });
            if !copied {
                remote.push(info);
            }
        }
        let ids: HashMap<String, String> = self.drive.list(&folders.files)?.into_iter().map(|e| (e.sha, e.id)).collect();
        let total = remote.iter().map(|info| info.size).sum();
        self.each(false, total, &remote, |info| {
            let lost = || Fault::Other("На Google Drive бракує частини файлів. На комп'ютері, де вони є, відкрий Lumenis і натисни «Синхронізувати», щоб надіслати їх знову.".into());
            let target = ready.join(&info.sha);
            self.drive.download(ids.get(&info.sha).ok_or_else(lost)?, &target)?;
            if !matches(&target, info) {
                return Err(Fault::Offline("файл завантажився не повністю".into()));
            }
            Ok(info.size)
        })
    }

    fn receive(&self, folders: &Folders, version: &str, there: Manifest, here: &Scan, keep: bool) -> Reply<Step<Outcome>> {
        self.fetch(folders, &there, here, here)?;
        let copy = if keep {
            let copy = self.copy_name()?;
            let root = self.store().data_folder()?;
            let store = Store::open_current(&root.join("lumenis.db"))?;
            store.ok_or_else(|| Fault::Other("Не знайдено базу даних.".into()))?.export(&copy)?;
            Some(copy)
        } else {
            None
        };
        let mut store = self.store();
        // Поки файли завантажувалися, тут могли щось змінити.
        if store.scan()?.content != here.content {
            if let Some(copy) = copy {
                std::fs::remove_file(copy)?;
            }
            return Ok(Step::Again);
        }
        store.receive(Incoming { manifest: there, version: version.into() })?;
        Ok(Step::Done(Outcome::Received { copy }))
    }

    // ---- Порядок на Drive ----

    /// Прибирає старі версії й ті, що програли. Не вдалося — приберемо наступного разу.
    fn trim(&self, all: &[Entry], head: &str) {
        let line = chain(all);
        if line.last().is_none_or(|e| e.id != head) {
            return;
        }
        // Спершу бічні: без свого початку вони могли б здатися головними.
        let side = all.iter().filter(|e| !line.iter().any(|l| l.id == e.id));
        let old = line.iter().take(line.len().saturating_sub(VERSIONS)).copied();
        for entry in side.chain(old) {
            if self.drive.delete(&entry.id).is_err() {
                return;
            }
        }
    }

    /// Раз на день повертає на Drive файли, які звідти зникли, і прибирає ті, що вже не потрібні
    /// жодній версії. `false` — зникла сама база, тож потрібна нова версія.
    fn tidy(&self, folders: &Folders, state: &SyncState, here: &Scan) -> Reply<bool> {
        let now = Utc::now();
        if !self.thorough && now.timestamp() - state.tidied < DAY {
            return Ok(true);
        }
        let root = self.store().data_folder()?;
        let wanted = here.files.iter().map(|(path, info)| (info.sha.clone(), (root.join(path), info.clone()))).collect();
        self.upload(folders, &wanted)?;
        // Файли читаємо до версій: нова версія не повинна послатися на те, що ми вважаємо зайвим.
        let files = self.drive.list(&folders.files)?;
        let mut used = BTreeSet::new();
        for version in self.versions(folders)? {
            let manifest = self.manifest(&version.id)?;
            if version.id == state.version && !files.iter().any(|f| f.sha == manifest.database.sha) {
                return Ok(false);
            }
            used.insert(manifest.database.sha);
            used.extend(manifest.files.into_values().map(|f| f.sha));
        }
        // Свіжі файли, можливо, саме надсилає інший комп'ютер.
        let fresh = (now - chrono::Duration::seconds(DAY)).format("%Y-%m-%dT%H:%M:%S").to_string();
        for file in files.iter().filter(|f| !used.contains(&f.sha) && f.created < fresh) {
            self.drive.delete(&file.id)?;
        }
        let store = self.store();
        store.save_sync_state(&SyncState { tidied: now.timestamp(), ..store.sync_state()? })?;
        Ok(true)
    }
}

fn matches(path: &Path, info: &FileInfo) -> bool {
    crate::store::hash_file(path).is_ok_and(|found| found == *info)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(id: &str, parent: &str) -> Entry {
        let properties = BTreeMap::from([("parent".to_string(), parent.to_string())]);
        Entry { id: id.into(), size: 0, sha: String::new(), created: String::new(), properties }
    }

    #[test]
    fn earliest_continuation_wins() {
        let ids = |all: &[Entry]| chain(all).iter().map(|e| e.id.clone()).collect::<Vec<_>>().join(" ");
        assert_eq!(ids(&[]), "");
        assert_eq!(ids(&[version("a", ""), version("b", "a"), version("x", "a"), version("c", "b")]), "a b c");
        // Початок уже прибрано.
        assert_eq!(ids(&[version("b", "a"), version("c", "b")]), "b c");
    }

    #[test]
    fn versions_are_compared_by_every_device() {
        let clock = |text: &str| -> BTreeMap<String, u64> {
            text.split(' ').map(|p| (p[..1].to_string(), p[1..].parse().unwrap())).collect()
        };
        assert!(includes(&clock("a2 b1"), &clock("a1")));
        assert!(!includes(&clock("a2"), &clock("a1 b1")));
    }
}
