//! Хід синхронізації. Запити до платформи й робота з базою розділені, щоб повільний
//! інтернет не зупиняв вікно:
//!
//! 1. `Store::moodle_ask` каже, що саме прочитати з платформи.
//! 2. [`Client::snapshot`] читає це.
//! 3. `Store::moodle_overview` порівнює прочитане з предметами.
//! 4. `Store::moodle_files` каже, які файли потрібні для вибраних змін, [`Client::fetch`] завантажує їх.
//! 5. `Store::moodle_write` записує вибране.

use super::client::{Client, Fault};
use super::{schedule_files, Course, CourseInfo, RemoteFile};
use crate::store::ScheduleFile;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Що прочитати з платформи.
#[derive(Debug, Default)]
pub struct Ask {
    pub semester: i64,
    pub user: i64,
    /// Курси, з якими звіряються предмети.
    pub courses: Vec<i64>,
    /// Завдання, які вже здано.
    pub sent: HashSet<i64>,
    /// Звідки розклад брали минулого разу.
    pub schedule: Option<ScheduleFile>,
    /// Файл, який імпортували вручну: його шукаємо за назвою.
    pub schedule_name: Option<String>,
    /// Курси, у яких може лежати розклад.
    pub search: Vec<i64>,
}

/// Розклад на платформі, новіший за перенесений у календар.
#[derive(Debug, Clone)]
pub struct NewSchedule {
    pub file: ScheduleFile,
    pub path: PathBuf,
}

/// Файл, схожий на розклад.
#[derive(Debug, Clone, Serialize)]
pub struct ScheduleChoice {
    pub course: i64,
    pub name: String,
    #[serde(skip)]
    pub file: RemoteFile,
}

/// Прочитане з платформи.
#[derive(Debug, Default)]
pub struct Snapshot {
    pub semester: i64,
    pub user: i64,
    pub courses: Vec<CourseInfo>,
    pub loaded: HashMap<i64, Course>,
    pub schedule: Option<NewSchedule>,
    /// Розклад знайдено, навіть якщо він не змінився.
    pub schedule_known: bool,
    /// З чого вибрати, коли невідомо, який файл потрібен.
    pub schedules: Vec<ScheduleChoice>,
    /// Показувати й те, від чого раніше відмовилися.
    pub declined: bool,
}

/// Завантажені файли за адресою на платформі й назви тих, які завантажити не вдалося.
#[derive(Debug, Default)]
pub struct Fetched {
    pub paths: HashMap<String, PathBuf>,
    pub failed: Vec<String>,
}

impl Client {
    pub fn snapshot(&self, courses: Vec<CourseInfo>, ask: Ask, dir: &Path) -> Result<Snapshot, Fault> {
        let mut snapshot = Snapshot { semester: ask.semester, user: ask.user, courses, ..Default::default() };
        self.load(&mut snapshot, &ask.courses, &ask.sent)?;
        self.find_schedule(&mut snapshot, &ask, dir)?;
        Ok(snapshot)
    }

    /// Дочитує курси, яких у знімку ще немає.
    pub fn load(&self, snapshot: &mut Snapshot, courses: &[i64], sent: &HashSet<i64>) -> Result<(), Fault> {
        let mut fresh = Vec::new();
        for id in courses.iter().filter(|id| !snapshot.loaded.contains_key(id)) {
            fresh.push(Course { grades: self.grades(*id, snapshot.user)?, ..self.course(*id)? });
        }
        self.assignments(&mut fresh, sent)?;
        snapshot.loaded.extend(fresh.into_iter().map(|c| (c.id, c)));
        Ok(())
    }

    fn find_schedule(&self, snapshot: &mut Snapshot, ask: &Ask, dir: &Path) -> Result<(), Fault> {
        let name = ask.schedule.as_ref().map(|s| &s.name).or(ask.schedule_name.as_ref());
        let known = ask.schedule.iter().map(|s| s.course);
        let mut seen = HashSet::new();
        for id in known.chain(ask.search.iter().copied()).filter(|id| seen.insert(*id)) {
            let course = match self.course(id) {
                // Курс могли закрити: розклад пошукаємо в інших.
                Err(Fault::Other(_)) => continue,
                other => other?,
            };
            for file in schedule_files(&course) {
                if name == Some(&file.name) {
                    let changed = file.changed;
                    let old = ask.schedule.as_ref().is_some_and(|s| s.changed == changed);
                    snapshot.schedule_known = true;
                    snapshot.schedules.clear();
                    if !old {
                        let path = self.download(&file, &dir.join("schedule"))?;
                        let file = ScheduleFile { course: id, name: file.name, changed };
                        snapshot.schedule = Some(NewSchedule { file, path });
                    }
                    return Ok(());
                }
                snapshot.schedules.push(ScheduleChoice { course: id, name: file.name.clone(), file });
            }
        }
        Ok(())
    }

    /// Завантажує файли. Один недоступний файл не зупиняє решту.
    pub fn fetch(&self, files: &[RemoteFile], dir: &Path) -> Result<Fetched, Fault> {
        let mut fetched = Fetched::default();
        for (at, file) in files.iter().enumerate() {
            if fetched.paths.contains_key(&file.url) {
                continue;
            }
            // У різних темах бувають файли з однаковим іменем.
            match self.download(file, &dir.join(at.to_string())) {
                Ok(path) => drop(fetched.paths.insert(file.url.clone(), path)),
                Err(Fault::Other(_)) => fetched.failed.push(file.name.clone()),
                Err(fault) => return Err(fault),
            }
        }
        Ok(fetched)
    }
}
