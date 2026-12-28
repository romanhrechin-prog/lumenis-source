//! База даних Lumenis: семестри, предмети, теми, завдання, оцінки, події, сесії фокусу та імпорти.

mod activity;
mod backup;
mod collect;
mod files;
mod focus;
mod grades;
mod import;
mod moodle;
mod notes;
mod relocate;
mod reminders;
mod rooms;
mod search;
mod study;
mod sync;
mod tasks;
mod topics;

use crate::schedule::Profile;
use crate::text::fold;
use crate::{Error, Result};
use chrono::{Local, NaiveDate, NaiveDateTime, NaiveTime};
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub use activity::ActiveDay;
pub use backup::{inspect, unpack, Backup, Unpacked};
pub use collect::{save_copy, Collected, Collection, Source, SubjectFile};
pub use files::linkable_name;
pub use focus::{About, Moment, Phase, Session, Timer};
pub use grades::{Grade, GradeInput, Unit};
pub use import::{ImportRequest, Preview, PreviewCourse, Summary};
pub use moodle::{ChangeId, Choice, Moodle, Overview, ScheduleFile, SubjectChanges, SyncReport};
pub use notes::{LinkTarget, Note, NoteInput};
pub use reminders::{remind_at, Reminder};
pub use rooms::RoomLink;
pub use search::{Hit, HitKind};
pub use study::Study;
pub use sync::{hash_file, scan_files, Contents, FileInfo, Incoming, Manifest, Scan, SyncState};
pub use tasks::{Status, Subtask, SubtaskInput, Task, TaskFile, TaskInput};
pub use topics::{web_address, PageSave, Role, Topic, TopicFile, TopicInput};

const DATABASE: &str = "lumenis.db";

/// Скільки кольорів предметів описано в `src/styles/tokens.css`.
const COLORS: i64 = 12;

/// Кожен елемент переводить базу на наступну версію. Старі не змінювати, лише додавати.
const MIGRATIONS: &[&str] = &["
    CREATE TABLE semesters (
        id INTEGER PRIMARY KEY,
        name TEXT NOT NULL,
        program TEXT NOT NULL DEFAULT '',
        start_date TEXT NOT NULL,
        end_date TEXT NOT NULL,
        active INTEGER NOT NULL DEFAULT 0,
        import_profile TEXT
    );
    CREATE TABLE subjects (
        id INTEGER PRIMARY KEY,
        semester_id INTEGER NOT NULL REFERENCES semesters(id) ON DELETE CASCADE,
        name TEXT NOT NULL,
        kind TEXT NOT NULL,
        teacher TEXT NOT NULL DEFAULT '',
        color INTEGER NOT NULL,
        url TEXT NOT NULL DEFAULT '',
        pinned INTEGER NOT NULL DEFAULT 0,
        import_key TEXT,
        updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
    );
    CREATE UNIQUE INDEX subjects_import_key ON subjects(semester_id, import_key);
    CREATE TABLE events (
        id INTEGER PRIMARY KEY,
        semester_id INTEGER NOT NULL REFERENCES semesters(id) ON DELETE CASCADE,
        subject_id INTEGER REFERENCES subjects(id) ON DELETE CASCADE,
        title TEXT NOT NULL,
        kind TEXT NOT NULL,
        date TEXT NOT NULL,
        start_time TEXT NOT NULL,
        end_time TEXT NOT NULL,
        room TEXT NOT NULL DEFAULT '',
        online INTEGER NOT NULL DEFAULT 0,
        teacher TEXT NOT NULL DEFAULT '',
        note TEXT NOT NULL DEFAULT '',
        usual_time TEXT,
        shared_with TEXT NOT NULL DEFAULT '[]',
        source TEXT NOT NULL CHECK (source IN ('import', 'manual')),
        -- Ключ імпорту: курс, дата й початок такими, як були у файлі.
        import_key TEXT,
        import_date TEXT,
        import_start TEXT,
        edited INTEGER NOT NULL DEFAULT 0
    );
    CREATE INDEX events_by_date ON events(semester_id, date);
    CREATE TABLE imports (
        id INTEGER PRIMARY KEY,
        semester_id INTEGER NOT NULL REFERENCES semesters(id) ON DELETE CASCADE,
        file_name TEXT NOT NULL,
        imported_at TEXT NOT NULL,
        profile TEXT NOT NULL,
        event_count INTEGER NOT NULL
    );
", "
    -- Папка предмета відносно папки даних, з'являється разом із першою темою.
    ALTER TABLE subjects ADD COLUMN folder TEXT;
    CREATE TABLE topics (
        id INTEGER PRIMARY KEY,
        subject_id INTEGER NOT NULL REFERENCES subjects(id) ON DELETE CASCADE,
        number INTEGER NOT NULL,
        title TEXT NOT NULL,
        date TEXT,
        done INTEGER NOT NULL DEFAULT 0,
        folder TEXT NOT NULL,
        updated_at INTEGER NOT NULL
    );
    CREATE INDEX topics_by_subject ON topics(subject_id, number);
    CREATE TABLE tasks (
        id INTEGER PRIMARY KEY,
        subject_id INTEGER NOT NULL REFERENCES subjects(id) ON DELETE CASCADE,
        topic_id INTEGER REFERENCES topics(id) ON DELETE SET NULL,
        title TEXT NOT NULL,
        description TEXT NOT NULL DEFAULT '',
        due_date TEXT,
        due_time TEXT,
        status TEXT NOT NULL DEFAULT 'todo' CHECK (status IN ('todo', 'doing', 'done')),
        priority INTEGER NOT NULL DEFAULT 1,
        completed_on TEXT
    );
    CREATE INDEX tasks_by_subject ON tasks(subject_id);
    CREATE INDEX tasks_by_topic ON tasks(topic_id);
    CREATE TABLE topic_files (
        id INTEGER PRIMARY KEY,
        topic_id INTEGER NOT NULL REFERENCES topics(id) ON DELETE CASCADE,
        role TEXT NOT NULL CHECK (role IN ('material', 'work')),
        name TEXT NOT NULL,
        url TEXT,
        size INTEGER NOT NULL DEFAULT 0,
        task_id INTEGER REFERENCES tasks(id) ON DELETE SET NULL,
        added_on TEXT NOT NULL
    );
    CREATE INDEX topic_files_by_topic ON topic_files(topic_id);
    CREATE INDEX topic_files_by_task ON topic_files(task_id);
", "
    ALTER TABLE subjects ADD COLUMN meeting_url TEXT NOT NULL DEFAULT '';
    -- Папка з файлами умови відносно папки даних, з'являється разом із першим файлом.
    ALTER TABLE tasks ADD COLUMN folder TEXT;
    CREATE TABLE task_files (
        id INTEGER PRIMARY KEY,
        task_id INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
        name TEXT NOT NULL,
        url TEXT,
        size INTEGER NOT NULL DEFAULT 0,
        added_on TEXT NOT NULL
    );
    CREATE INDEX task_files_by_task ON task_files(task_id);
    -- Текст і теги нотатки живуть лише у файлі .md; path — відносно папки даних.
    CREATE TABLE notes (
        id INTEGER PRIMARY KEY,
        semester_id INTEGER NOT NULL REFERENCES semesters(id) ON DELETE CASCADE,
        subject_id INTEGER REFERENCES subjects(id) ON DELETE CASCADE,
        title TEXT NOT NULL,
        path TEXT NOT NULL,
        created_at INTEGER NOT NULL,
        updated_at INTEGER NOT NULL
    );
    CREATE INDEX notes_by_subject ON notes(subject_id);
", "
    CREATE TABLE settings (
        key TEXT PRIMARY KEY,
        value TEXT NOT NULL
    );
    -- За скільки годин нагадати: NULL — як у Налаштуваннях, 0 — не нагадувати.
    ALTER TABLE tasks ADD COLUMN remind_hours INTEGER;
    -- Момент нагадування, про який уже було системне сповіщення.
    ALTER TABLE tasks ADD COLUMN notified TEXT;
    -- Момент нагадування або терміну, який уже переглянули під дзвіником.
    ALTER TABLE tasks ADD COLUMN seen TEXT;
    CREATE TABLE subtasks (
        id INTEGER PRIMARY KEY,
        task_id INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
        position INTEGER NOT NULL,
        title TEXT NOT NULL,
        done INTEGER NOT NULL DEFAULT 0
    );
    CREATE INDEX subtasks_by_task ON subtasks(task_id, position);
    -- Оцінка лишається, навіть якщо завдання видалили, тому має власну назву.
    CREATE TABLE grades (
        id INTEGER PRIMARY KEY,
        subject_id INTEGER NOT NULL REFERENCES subjects(id) ON DELETE CASCADE,
        task_id INTEGER UNIQUE REFERENCES tasks(id) ON DELETE SET NULL,
        title TEXT NOT NULL,
        unit TEXT NOT NULL CHECK (unit IN ('scale', 'percent')),
        value REAL NOT NULL,
        date TEXT NOT NULL
    );
    CREATE INDEX grades_by_subject ON grades(subject_id, date);
", "
    -- Час навчання лишається в статистиці, навіть якщо предмет чи завдання видалили.
    CREATE TABLE focus_sessions (
        id INTEGER PRIMARY KEY,
        semester_id INTEGER NOT NULL REFERENCES semesters(id) ON DELETE CASCADE,
        subject_id INTEGER REFERENCES subjects(id) ON DELETE SET NULL,
        task_id INTEGER REFERENCES tasks(id) ON DELETE SET NULL,
        note TEXT NOT NULL DEFAULT '',
        started_at TEXT NOT NULL,
        ended_at TEXT NOT NULL,
        -- Без пауз, тому може бути менше, ніж від початку до кінця.
        seconds INTEGER NOT NULL
    );
    CREATE INDEX focus_sessions_by_semester ON focus_sessions(semester_id, started_at);
    CREATE INDEX focus_sessions_by_subject ON focus_sessions(subject_id);
    CREATE INDEX focus_sessions_by_task ON focus_sessions(task_id);
", "
    -- Нова одиниця 'pass': зараховано (1) або ні (0), без числа. Обмеження CHECK
    -- в SQLite змінити не можна, тож таблиця створюється наново.
    CREATE TABLE grades_new (
        id INTEGER PRIMARY KEY,
        subject_id INTEGER NOT NULL REFERENCES subjects(id) ON DELETE CASCADE,
        task_id INTEGER UNIQUE REFERENCES tasks(id) ON DELETE SET NULL,
        title TEXT NOT NULL,
        unit TEXT NOT NULL CHECK (unit IN ('scale', 'percent', 'pass')),
        value REAL NOT NULL,
        date TEXT NOT NULL
    );
    INSERT INTO grades_new (id, subject_id, task_id, title, unit, value, date)
        SELECT id, subject_id, task_id, title, unit, value, date FROM grades;
    DROP TABLE grades;
    ALTER TABLE grades_new RENAME TO grades;
    CREATE INDEX grades_by_subject ON grades(subject_id, date);
", "
    -- Курс платформи, з яким звіряється предмет; NULL — користувач вирішив не звіряти.
    CREATE TABLE moodle_courses (
        subject_id INTEGER PRIMARY KEY REFERENCES subjects(id) ON DELETE CASCADE,
        course_id INTEGER
    );
    -- Що вже перенесено з платформи. Запис без теми й завдання означає, що користувач
    -- відмовився від цього або видалив його, тож удруге не пропонуємо.
    CREATE TABLE moodle_items (
        subject_id INTEGER NOT NULL REFERENCES subjects(id) ON DELETE CASCADE,
        key TEXT NOT NULL,
        topic_id INTEGER REFERENCES topics(id) ON DELETE SET NULL,
        task_id INTEGER REFERENCES tasks(id) ON DELETE SET NULL,
        value TEXT NOT NULL DEFAULT '',
        PRIMARY KEY (subject_id, key)
    );
", "
    -- Місце плитки, на яке її перетягнули; NULL — за абеткою.
    ALTER TABLE subjects ADD COLUMN position INTEGER;
    ALTER TABLE moodle_items ADD COLUMN grade_id INTEGER REFERENCES grades(id) ON DELETE SET NULL;
    -- Кімнати онлайн-занять із платформи. Без дати — стала для всіх занять предмета.
    CREATE TABLE rooms (
        id INTEGER PRIMARY KEY,
        subject_id INTEGER NOT NULL REFERENCES subjects(id) ON DELETE CASCADE,
        module INTEGER,
        name TEXT NOT NULL,
        url TEXT NOT NULL,
        date TEXT,
        time TEXT
    );
    CREATE INDEX rooms_by_subject ON rooms(subject_id);
    -- Які сторінки того дня писали. Решту для графіка активності видно з інших таблиць.
    CREATE TABLE writing (
        date TEXT NOT NULL,
        page TEXT NOT NULL,
        PRIMARY KEY (date, page)
    ) WITHOUT ROWID;
    INSERT OR IGNORE INTO writing (date, page)
        SELECT date(created_at, 'unixepoch', 'localtime'), 'note ' || id FROM notes;
    INSERT OR IGNORE INTO writing (date, page)
        SELECT date(updated_at, 'unixepoch', 'localtime'), 'note ' || id FROM notes;
"];

#[derive(Debug, Clone, Serialize)]
pub struct Semester {
    pub id: i64,
    pub name: String,
    pub program: String,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
    pub active: bool,
    /// Дата останнього імпорту розкладу.
    pub last_import: Option<NaiveDate>,
    /// Спеціалізація й підгрупи, з якими востаннє імпортували розклад.
    pub import_profile: Option<Profile>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SemesterInput {
    pub name: String,
    pub program: String,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
}

#[derive(Debug, Clone, Serialize)]
pub struct Subject {
    pub id: i64,
    pub name: String,
    pub kind: String,
    pub teacher: String,
    pub color: i64,
    pub url: String,
    /// Посилання на онлайн-заняття (Teams, Zoom).
    pub meeting_url: String,
    pub pinned: bool,
    pub event_count: i64,
    pub topics: i64,
    pub topics_done: i64,
    /// Середня оцінка у шкалі 2–5.
    pub average: Option<f64>,
    /// Остання зміна предмета, його тем, завдань чи нотаток, секунди Unix.
    pub updated_at: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SubjectInput {
    pub name: String,
    pub kind: String,
    pub teacher: String,
    /// `None` — підібрати автоматично.
    pub color: Option<i64>,
    pub url: String,
    pub meeting_url: String,
    pub pinned: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Event {
    pub id: i64,
    pub subject_id: Option<i64>,
    pub title: String,
    pub kind: String,
    pub color: Option<i64>,
    pub date: NaiveDate,
    pub start: String,
    pub end: String,
    pub room: String,
    pub online: bool,
    pub teacher: String,
    pub note: String,
    pub usual_time: Option<String>,
    pub shared_with: Vec<String>,
    pub imported: bool,
    pub edited: bool,
    /// Куди заходити на онлайн-заняття: перша кімната найімовірніша.
    pub rooms: Vec<RoomLink>,
    /// Предмет звіряється з курсом платформи, тож кімната може ще з'явитися.
    pub synced: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct EventInput {
    pub subject_id: Option<i64>,
    pub title: String,
    pub kind: String,
    pub date: NaiveDate,
    pub start: String,
    pub end: String,
    pub room: String,
    pub online: bool,
    pub teacher: String,
    pub note: String,
}

fn required(value: &str, what: &str) -> Result<String> {
    let value = value.trim();
    if value.is_empty() {
        return Err(Error::new(format!("Заповни поле «{what}».")));
    }
    Ok(value.to_string())
}

/// Приводить час до «ГГ:ХХ», щоб рядки в базі правильно сортувалися.
fn clock(value: &str) -> Result<String> {
    NaiveTime::parse_from_str(value.trim(), "%H:%M")
        .map(|t| t.format("%H:%M").to_string())
        .map_err(|_| Error::new(format!("Неправильний час: «{value}».")))
}

impl SemesterInput {
    fn check(&self) -> Result<String> {
        if self.end_date <= self.start_date {
            return Err(Error::new("Кінець семестру має бути пізніше за початок."));
        }
        required(&self.name, "Назва")
    }
}

impl EventInput {
    fn normalized(mut self) -> Result<Self> {
        self.title = required(&self.title, "Назва")?;
        self.start = clock(&self.start)?;
        self.end = clock(&self.end)?;
        if self.end <= self.start {
            return Err(Error::new("Кінець події має бути пізніше за початок."));
        }
        if self.online {
            self.room.clear();
        }
        Ok(self)
    }
}

pub struct Store {
    db: Connection,
    /// Папка даних. `None` — база лише в пам'яті, без тем і файлів.
    dir: Option<PathBuf>,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        let dir = path.parent().unwrap_or(Path::new("."));
        std::fs::create_dir_all(dir)?;
        let db = Connection::open(path)?;
        let version = schema_version(&db)?;
        if version > 0 && version < MIGRATIONS.len() {
            // Копія на випадок, якщо з оновленням щось піде не так.
            let backup = path.with_extension(format!("v{version}.db"));
            if !backup.exists() {
                db.execute("VACUUM INTO ?1", [backup.to_string_lossy()])?;
            }
        }
        Self::prepare(db, Some(dir.to_path_buf()))
    }

    /// Для фонових нагадувань: відкриває лише наявну базу саме цієї версії.
    /// Створює й оновлює базу тільки вікно застосунку.
    pub fn open_current(path: &Path) -> Result<Option<Self>> {
        if !path.exists() {
            return Ok(None);
        }
        let flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let db = Connection::open_with_flags(path, flags)?;
        if schema_version(&db)? != MIGRATIONS.len() {
            return Ok(None);
        }
        let dir = path.parent().unwrap_or(Path::new("."));
        Ok(Some(Self::prepare(db, Some(dir.to_path_buf()))?))
    }

    pub fn in_memory() -> Result<Self> {
        Self::prepare(Connection::open_in_memory()?, None)
    }

    fn prepare(mut db: Connection, dir: Option<PathBuf>) -> Result<Self> {
        db.pragma_update(None, "foreign_keys", true)?;
        let version = schema_version(&db)?;
        if version > MIGRATIONS.len() {
            return Err(Error::new(
                "Цю папку даних створено новішою версією Lumenis. Онови застосунок.",
            ));
        }
        // Без потреби файл бази не чіпаємо: фонові нагадування відкривають його часто.
        if version < MIGRATIONS.len() {
            let tx = db.transaction()?;
            for sql in &MIGRATIONS[version..] {
                tx.execute_batch(sql)?;
            }
            tx.pragma_update(None, "user_version", MIGRATIONS.len() as i64)?;
            tx.commit()?;
        }
        Ok(Self { db, dir })
    }

    fn root(&self) -> Result<&Path> {
        self.dir.as_deref().ok_or_else(|| Error::new("Папку даних не відкрито."))
    }

    /// Папки предметів, у яких уже є теми, нотатки або файли завдань.
    fn folders(&self, filter: &str, id: i64) -> Result<Vec<PathBuf>> {
        let sql = format!("SELECT folder FROM subjects WHERE folder IS NOT NULL AND {filter} = ?1");
        let mut query = self.db.prepare(&sql)?;
        let folders: Vec<String> =
            query.query_map([id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        if folders.is_empty() {
            return Ok(Vec::new());
        }
        let root = self.root()?;
        Ok(folders.into_iter().map(|f| root.join(f)).collect())
    }

    // ---- Семестри ----

    pub fn semesters(&self) -> Result<Vec<Semester>> {
        let mut query = self.db.prepare(
            "SELECT id, name, program, start_date, end_date, active,
                    (SELECT max(imported_at) FROM imports WHERE semester_id = semesters.id),
                    import_profile
             FROM semesters ORDER BY start_date, id",
        )?;
        let rows = query.query_map([], |r| {
            Ok(Semester {
                id: r.get(0)?,
                name: r.get(1)?,
                program: r.get(2)?,
                start_date: date(r, 3)?,
                end_date: date(r, 4)?,
                active: r.get(5)?,
                last_import: r
                    .get::<_, Option<String>>(6)?
                    .and_then(|s| s.parse().ok()),
                import_profile: r
                    .get::<_, Option<String>>(7)?
                    .and_then(|s| serde_json::from_str(&s).ok()),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    fn semester(&self, id: i64) -> Result<Semester> {
        self.semesters()?
            .into_iter()
            .find(|s| s.id == id)
            .ok_or_else(|| Error::new("Семестр не знайдено."))
    }

    /// Новий семестр одразу стає активним.
    pub fn create_semester(&mut self, input: &SemesterInput) -> Result<i64> {
        let name = input.check()?;
        let tx = self.db.transaction()?;
        tx.execute("UPDATE semesters SET active = 0", [])?;
        tx.execute(
            "INSERT INTO semesters (name, program, start_date, end_date, active)
             VALUES (?1, ?2, ?3, ?4, 1)",
            params![
                name,
                input.program.trim(),
                input.start_date.to_string(),
                input.end_date.to_string()
            ],
        )?;
        let id = tx.last_insert_rowid();
        tx.commit()?;
        Ok(id)
    }

    pub fn update_semester(&mut self, id: i64, input: &SemesterInput) -> Result<()> {
        let name = input.check()?;
        self.db.execute(
            "UPDATE semesters SET name = ?2, program = ?3, start_date = ?4, end_date = ?5
             WHERE id = ?1",
            params![
                id,
                name,
                input.program.trim(),
                input.start_date.to_string(),
                input.end_date.to_string()
            ],
        )?;
        Ok(())
    }

    pub fn activate_semester(&mut self, id: i64) -> Result<()> {
        self.semester(id)?;
        self.db
            .execute("UPDATE semesters SET active = (id = ?1)", [id])?;
        Ok(())
    }

    /// Видаляє семестр разом із предметами й подіями. Усі файли йдуть у «Видалене».
    pub fn delete_semester(&mut self, id: i64) -> Result<()> {
        // Нотатки без предмета лежать окремо від папок предметів.
        let mut folders = self.loose_notes(id)?;
        folders.extend(self.folders("semester_id", id)?);
        let dir = self.dir.clone();
        let tx = self.db.transaction()?;
        tx.execute("DELETE FROM semesters WHERE id = ?1", [id])?;
        tx.execute(
            "UPDATE semesters SET active = 1
             WHERE id = (SELECT id FROM semesters ORDER BY start_date DESC LIMIT 1)
               AND NOT EXISTS (SELECT 1 FROM semesters WHERE active)",
            [],
        )?;
        discard_all(dir.as_deref(), &folders)?;
        tx.commit()?;
        Ok(())
    }

    // ---- Предмети ----

    pub fn subjects(&self, semester: i64) -> Result<Vec<Subject>> {
        let mut query = self.db.prepare(
            "SELECT id, name, kind, teacher, color, url, pinned,
                    (SELECT count(*) FROM events WHERE subject_id = subjects.id),
                    meeting_url, CAST(strftime('%s', updated_at) AS INTEGER),
                    (SELECT count(*) FROM topics WHERE subject_id = subjects.id),
                    (SELECT count(*) FROM topics WHERE subject_id = subjects.id AND done)
             FROM subjects WHERE semester_id = ?1",
        )?;
        let rows = query.query_map([semester], |r| {
            Ok(Subject {
                id: r.get(0)?,
                name: r.get(1)?,
                kind: r.get(2)?,
                teacher: r.get(3)?,
                color: r.get(4)?,
                url: r.get(5)?,
                pinned: r.get(6)?,
                event_count: r.get(7)?,
                meeting_url: r.get(8)?,
                updated_at: r.get(9)?,
                topics: r.get(10)?,
                topics_done: r.get(11)?,
                average: None,
            })
        })?;
        let mut subjects: Vec<Subject> = rows.collect::<rusqlite::Result<_>>()?;
        let averages = self.averages(semester)?;
        for subject in &mut subjects {
            subject.average = averages.get(&subject.id).copied();
        }
        let places = self.places(semester)?;
        subjects.sort_by_key(|s| {
            // Нові предмети стають після тих, які вже розставили.
            let place = places.get(&s.id).copied().unwrap_or(i64::MAX);
            (!s.pinned, place, fold(&s.name), s.kind.clone())
        });
        Ok(subjects)
    }

    /// Місця плиток, які користувач розставив сам.
    fn places(&self, semester: i64) -> Result<HashMap<i64, i64>> {
        let mut query =
            self.db.prepare("SELECT id, position FROM subjects WHERE semester_id = ?1 AND position IS NOT NULL")?;
        let rows = query.query_map([semester], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Запам'ятовує порядок плиток. Закріплені все одно лишаються першими.
    pub fn order_subjects(&mut self, ids: &[i64]) -> Result<()> {
        let tx = self.db.transaction()?;
        for (at, id) in ids.iter().enumerate() {
            tx.execute("UPDATE subjects SET position = ?2 WHERE id = ?1", params![id, at as i64])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn create_subject(&mut self, semester: i64, input: &SubjectInput) -> Result<i64> {
        self.semester(semester)?;
        let tx = self.db.transaction()?;
        let id = insert_subject(&tx, semester, input)?;
        tx.commit()?;
        Ok(id)
    }

    pub fn update_subject(&mut self, id: i64, input: &SubjectInput) -> Result<()> {
        let name = required(&input.name, "Назва")?;
        self.db.execute(
            "UPDATE subjects SET name = ?2, kind = ?3, teacher = ?4,
                    color = coalesce(?5, color), url = ?6, pinned = ?7, meeting_url = ?8,
                    updated_at = CURRENT_TIMESTAMP
             WHERE id = ?1",
            params![
                id,
                name,
                input.kind,
                input.teacher.trim(),
                input.color,
                input.url.trim(),
                input.pinned,
                meeting_address(input)?
            ],
        )?;
        Ok(())
    }

    /// Закріплення — це порядок плиток, а не зміна предмета, тож `updated_at` не чіпаємо.
    pub fn pin_subject(&mut self, id: i64, pinned: bool) -> Result<()> {
        self.db.execute("UPDATE subjects SET pinned = ?2 WHERE id = ?1", params![id, pinned])?;
        Ok(())
    }

    /// Видаляє предмет разом із його подіями й завданнями. Його папка йде у «Видалене».
    pub fn delete_subject(&mut self, id: i64) -> Result<()> {
        let folders = self.folders("id", id)?;
        let dir = self.dir.clone();
        let tx = self.db.transaction()?;
        tx.execute("DELETE FROM subjects WHERE id = ?1", [id])?;
        discard_all(dir.as_deref(), &folders)?;
        tx.commit()?;
        Ok(())
    }

    // ---- Події ----

    /// Події семестру за датами включно, від найранішої.
    pub fn events(&self, semester: i64, from: NaiveDate, to: NaiveDate) -> Result<Vec<Event>> {
        self.events_at(semester, from, to, Local::now().naive_local())
    }

    /// `now` потрібне, щоб під час довгої лекції вибрати кімнату саме її нинішньої частини.
    pub fn events_at(&self, semester: i64, from: NaiveDate, to: NaiveDate, now: NaiveDateTime) -> Result<Vec<Event>> {
        let mut query = self.db.prepare(
            "SELECT e.id, e.subject_id, coalesce(s.name, e.title), e.kind, s.color, e.date,
                    e.start_time, e.end_time, e.room, e.online, e.teacher, e.note,
                    e.usual_time, e.shared_with, e.source = 'import', e.edited, e.title,
                    m.course_id IS NOT NULL AND EXISTS (SELECT 1 FROM settings WHERE key = 'moodle')
             FROM events e LEFT JOIN subjects s ON s.id = e.subject_id
             LEFT JOIN moodle_courses m ON m.subject_id = e.subject_id
             WHERE e.semester_id = ?1 AND e.date BETWEEN ?2 AND ?3
             ORDER BY e.date, e.start_time, e.end_time, e.id",
        )?;
        let rows = query.query_map(params![semester, from.to_string(), to.to_string()], |r| {
            let imported: bool = r.get(14)?;
            let edited: bool = r.get(15)?;
            Ok(Event {
                id: r.get(0)?,
                subject_id: r.get(1)?,
                // Імпортоване заняття називається як предмет, навіть якщо предмет
                // перейменували. Власна чи змінена вручну подія має свою назву.
                title: r.get(if imported && !edited { 2 } else { 16 })?,
                kind: r.get(3)?,
                color: r.get(4)?,
                date: date(r, 5)?,
                start: r.get(6)?,
                end: r.get(7)?,
                room: r.get(8)?,
                online: r.get(9)?,
                teacher: r.get(10)?,
                note: r.get(11)?,
                usual_time: r.get(12)?,
                shared_with: serde_json::from_str(&r.get::<_, String>(13)?).unwrap_or_default(),
                imported,
                edited,
                rooms: Vec::new(),
                synced: r.get(17)?,
            })
        })?;
        let mut events = rows.collect::<rusqlite::Result<Vec<Event>>>()?;
        self.fill_rooms(semester, &mut events, now)?;
        Ok(events)
    }

    pub fn create_event(&mut self, semester: i64, input: EventInput) -> Result<i64> {
        self.semester(semester)?;
        let e = input.normalized()?;
        self.db.execute(
            "INSERT INTO events (semester_id, subject_id, title, kind, date, start_time, end_time,
                                 room, online, teacher, note, source)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 'manual')",
            params![
                semester,
                e.subject_id,
                e.title,
                e.kind,
                e.date.to_string(),
                e.start,
                e.end,
                e.room.trim(),
                e.online,
                e.teacher.trim(),
                e.note.trim()
            ],
        )?;
        Ok(self.db.last_insert_rowid())
    }

    /// Змінене вручну заняття позначається, щоб повторний імпорт його не перезаписав.
    pub fn update_event(&mut self, id: i64, input: EventInput) -> Result<()> {
        let e = input.normalized()?;
        self.db.execute(
            "UPDATE events SET subject_id = ?2, title = ?3, kind = ?4, date = ?5, start_time = ?6,
                    end_time = ?7, room = ?8, online = ?9, teacher = ?10, note = ?11,
                    usual_time = CASE WHEN date = ?5 AND start_time = ?6 AND end_time = ?7
                                      THEN usual_time END,
                    edited = (source = 'import')
             WHERE id = ?1",
            params![
                id,
                e.subject_id,
                e.title,
                e.kind,
                e.date.to_string(),
                e.start,
                e.end,
                e.room.trim(),
                e.online,
                e.teacher.trim(),
                e.note.trim()
            ],
        )?;
        Ok(())
    }

    pub fn delete_event(&mut self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM events WHERE id = ?1", [id])?;
        Ok(())
    }
}

fn schema_version(db: &Connection) -> Result<usize> {
    Ok(db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? as usize)
}

fn discard_all(root: Option<&Path>, folders: &[PathBuf]) -> Result<()> {
    let Some(root) = root else { return Ok(()) };
    for folder in folders {
        files::discard(root, folder)?;
        // Порожні папки семестру більше не потрібні; непорожні лишаться.
        for parent in folder.ancestors().skip(1).take_while(|p| *p != root) {
            if std::fs::remove_dir(parent).is_err() {
                break;
            }
        }
    }
    Ok(())
}

fn date(row: &Row, column: usize) -> rusqlite::Result<NaiveDate> {
    row.get::<_, String>(column)?.parse().map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(column, rusqlite::types::Type::Text, Box::new(e))
    })
}

fn meeting_address(input: &SubjectInput) -> Result<String> {
    if input.meeting_url.trim().is_empty() { Ok(String::new()) } else { web_address(&input.meeting_url) }
}

/// Створює предмет і приєднує до нього заняття, імпортовані раніше без плитки.
fn insert_subject(db: &Connection, semester: i64, input: &SubjectInput) -> Result<i64> {
    let name = required(&input.name, "Назва")?;
    let key = format!("{}|{}", fold(&name), input.kind);
    let taken = db
        .query_row(
            "SELECT 1 FROM subjects WHERE semester_id = ?1 AND import_key = ?2",
            params![semester, key],
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    if taken {
        return Err(Error::new("Такий предмет цього типу вже є в семестрі."));
    }
    let color = match input.color {
        Some(color) => color,
        None => pick_color(db, semester, &name)?,
    };
    db.execute(
        "INSERT INTO subjects (semester_id, name, kind, teacher, color, url, pinned, import_key,
                               meeting_url)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            semester,
            name,
            input.kind,
            input.teacher.trim(),
            color,
            input.url.trim(),
            input.pinned,
            key,
            meeting_address(input)?
        ],
    )?;
    let id = db.last_insert_rowid();
    db.execute(
        "UPDATE events SET subject_id = ?1
         WHERE semester_id = ?2 AND import_key = ?3 AND subject_id IS NULL",
        params![id, semester, key],
    )?;
    Ok(id)
}

/// Лекція й лабораторна одного курсу мають спільний колір, новий курс бере
/// той, що використано найменше.
fn pick_color(db: &Connection, semester: i64, name: &str) -> Result<i64> {
    let mut query = db.prepare("SELECT name, color FROM subjects WHERE semester_id = ?1")?;
    let used: Vec<(String, i64)> = query
        .query_map([semester], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    if let Some((_, color)) = used.iter().find(|(n, _)| fold(n) == fold(name)) {
        return Ok(*color);
    }
    Ok((1..=COLORS)
        .min_by_key(|c| used.iter().filter(|(_, u)| u == c).count())
        .unwrap_or(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_from_older_versions_survives_the_update() {
        for old in 1..MIGRATIONS.len() {
            let dir = std::env::temp_dir().join(format!("lumenis-update-{old}-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join("lumenis.db");
            {
                let db = Connection::open(&path).unwrap();
                db.execute_batch(&MIGRATIONS[..old].concat()).unwrap();
                db.execute_batch(
                    "INSERT INTO semesters VALUES (1, 'Осінь', '', '2026-10-01', '2027-02-15', 1, NULL);
                     INSERT INTO subjects (id, semester_id, name, kind, color) VALUES (7, 1, 'Java', 'lab', 3);",
                )
                .unwrap();
                if old >= 2 {
                    db.execute_batch(
                        "INSERT INTO tasks (id, subject_id, title, due_date) VALUES (4, 7, 'Лаб', '2026-12-30');",
                    )
                    .unwrap();
                }
                if old >= 4 {
                    db.execute_batch(
                        "INSERT INTO grades VALUES (9, 7, 4, 'Лаб', 'percent', 86.5, '2026-12-20');",
                    )
                    .unwrap();
                }
                db.pragma_update(None, "user_version", old as i64).unwrap();
            }
            // Стара база в резервній копії теж читається.
            let archive = std::env::temp_dir().join(format!("lumenis-update-{old}-{}.zip", std::process::id()));
            Store { db: Connection::open(&path).unwrap(), dir: Some(dir.clone()) }.export(&archive).unwrap();
            let copy = unpack(&archive, &dir).unwrap();
            assert_eq!(inspect(&archive).unwrap().tasks, i64::from(old >= 2));
            drop(copy);
            std::fs::remove_file(archive).unwrap();
            for _ in 0..2 {
                let store = Store::open(&path).unwrap();
                assert_eq!(schema_version(&store.db).unwrap(), MIGRATIONS.len());
                let subject = &store.subjects(1).unwrap()[0];
                assert_eq!((subject.id, subject.name.as_str(), subject.color), (7, "Java", 3));
                assert!(subject.updated_at > 0);
                let tasks = store.tasks(1).unwrap();
                assert_eq!(tasks.iter().map(|t| t.id).collect::<Vec<_>>(), if old >= 2 { vec![4] } else { vec![] });
                let grades = store.grades(1).unwrap();
                let grades: Vec<_> = grades.iter().map(|g| (g.id, g.task_id, g.unit, g.value)).collect();
                assert_eq!(grades, if old >= 4 { vec![(9, Some(4), Unit::Percent, 86.5)] } else { vec![] });
            }
            let backup = Connection::open(dir.join(format!("lumenis.v{old}.db"))).unwrap();
            assert_eq!(schema_version(&backup).unwrap(), old);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}
