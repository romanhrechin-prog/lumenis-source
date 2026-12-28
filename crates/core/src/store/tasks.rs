//! Завдання з дедлайнами. Належать предмету, за бажанням — темі.
//!
//! Файли з умовою від викладача лежать у `Семестр/Предмет/Завдання/Назва завдання/`,
//! тож не залежать від теми. Виконана робота — окремо, у папці теми.

use super::reminders::{remind_at, stamp};
use super::topics::{subject_folder, today, touch_subject, web_link};
use super::{clock, date, files, required, Store};
use crate::{Error, Result};
use chrono::{Local, NaiveDate, NaiveDateTime};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Todo,
    Doing,
    Done,
}

impl Status {
    fn id(self) -> &'static str {
        match self {
            Status::Todo => "todo",
            Status::Doing => "doing",
            Status::Done => "done",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Task {
    pub id: i64,
    pub subject_id: i64,
    pub topic_id: Option<i64>,
    pub title: String,
    pub description: String,
    pub due_date: Option<NaiveDate>,
    pub due_time: Option<String>,
    pub status: Status,
    /// 0 — низький, 1 — звичайний, 2 — високий.
    pub priority: i64,
    pub completed_on: Option<NaiveDate>,
    /// За скільки годин нагадати: `None` — як у Налаштуваннях, 0 — не нагадувати.
    pub remind_hours: Option<i64>,
    pub subtasks: Vec<Subtask>,
    /// Умова завдання: файли й посилання від викладача.
    pub files: Vec<TaskFile>,
}

/// Пункт чекліста всередині завдання.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Subtask {
    pub id: i64,
    pub title: String,
    pub done: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SubtaskInput {
    /// `None` — новий пункт.
    pub id: Option<i64>,
    pub title: String,
    pub done: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct TaskFile {
    pub id: i64,
    pub name: String,
    /// Заповнено лише для посилань.
    pub url: Option<String>,
    pub size: i64,
    pub added_on: NaiveDate,
    /// Файл прибрали з папки поза застосунком.
    pub missing: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TaskInput {
    pub topic_id: Option<i64>,
    pub title: String,
    pub description: String,
    pub due_date: Option<NaiveDate>,
    pub due_time: Option<String>,
    pub status: Status,
    pub priority: i64,
    pub remind_hours: Option<i64>,
    /// Увесь чекліст по порядку: пункти, яких тут немає, видаляються.
    pub subtasks: Vec<SubtaskInput>,
}

impl Store {
    /// Завдання семестру: спершу невиконані з найближчим терміном.
    pub fn tasks(&self, semester: i64) -> Result<Vec<Task>> {
        let mut query = self.db.prepare(
            "SELECT t.id, t.subject_id, t.topic_id, t.title, t.description, t.due_date, t.due_time,
                    t.status, t.priority, t.completed_on, t.remind_hours
             FROM tasks t JOIN subjects s ON s.id = t.subject_id
             WHERE s.semester_id = ?1
             ORDER BY t.status = 'done', t.due_date IS NULL, t.due_date,
                      coalesce(t.due_time, '24:00'), t.priority DESC, t.id",
        )?;
        let rows = query.query_map([semester], |r| {
            let day = |column| -> rusqlite::Result<Option<NaiveDate>> {
                r.get::<_, Option<String>>(column)?.map(|_| date(r, column)).transpose()
            };
            Ok(Task {
                id: r.get(0)?,
                subject_id: r.get(1)?,
                topic_id: r.get(2)?,
                title: r.get(3)?,
                description: r.get(4)?,
                due_date: day(5)?,
                due_time: r.get(6)?,
                status: match r.get::<_, String>(7)?.as_str() {
                    "done" => Status::Done,
                    "doing" => Status::Doing,
                    _ => Status::Todo,
                },
                priority: r.get(8)?,
                completed_on: day(9)?,
                remind_hours: r.get(10)?,
                subtasks: Vec::new(),
                files: Vec::new(),
            })
        })?;
        let mut tasks: Vec<Task> = rows.collect::<rusqlite::Result<_>>()?;
        let mut files = self.task_files(semester)?;
        let mut subtasks = self.subtasks(semester)?;
        for task in &mut tasks {
            task.subtasks = subtasks.remove(&task.id).unwrap_or_default();
            task.files = files.remove(&task.id).unwrap_or_default();
        }
        Ok(tasks)
    }

    fn subtasks(&self, semester: i64) -> Result<HashMap<i64, Vec<Subtask>>> {
        let mut query = self.db.prepare(
            "SELECT b.task_id, b.id, b.title, b.done
             FROM subtasks b JOIN tasks t ON t.id = b.task_id JOIN subjects s ON s.id = t.subject_id
             WHERE s.semester_id = ?1 ORDER BY b.position, b.id",
        )?;
        let mut found: HashMap<i64, Vec<Subtask>> = HashMap::new();
        let mut rows = query.query([semester])?;
        while let Some(r) = rows.next()? {
            let subtask = Subtask { id: r.get(1)?, title: r.get(2)?, done: r.get(3)? };
            found.entry(r.get(0)?).or_default().push(subtask);
        }
        Ok(found)
    }

    fn task_files(&self, semester: i64) -> Result<HashMap<i64, Vec<TaskFile>>> {
        let mut query = self.db.prepare(
            "SELECT f.id, f.name, f.url, f.size, f.added_on, f.task_id, t.folder
             FROM task_files f JOIN tasks t ON t.id = f.task_id
                  JOIN subjects s ON s.id = t.subject_id
             WHERE s.semester_id = ?1 ORDER BY f.id",
        )?;
        let mut found: HashMap<i64, Vec<TaskFile>> = HashMap::new();
        let mut rows = query.query([semester])?;
        while let Some(r) = rows.next()? {
            let name: String = r.get(1)?;
            let url: Option<String> = r.get(2)?;
            let folder: Option<String> = r.get(6)?;
            let exists = match (&url, &self.dir, folder) {
                (Some(_), ..) => true,
                (None, Some(root), Some(folder)) => root.join(folder).join(&name).exists(),
                _ => false,
            };
            found.entry(r.get(5)?).or_default().push(TaskFile {
                id: r.get(0)?,
                name,
                url,
                size: r.get(3)?,
                added_on: date(r, 4)?,
                missing: !exists,
            });
        }
        Ok(found)
    }

    pub fn create_task(&mut self, subject: i64, input: &TaskInput) -> Result<i64> {
        let tx = self.db.transaction()?;
        tx.execute("INSERT INTO tasks (subject_id, title) VALUES (?1, '')", [subject])?;
        let id = tx.last_insert_rowid();
        write_task(&tx, id, input)?;
        tx.commit()?;
        Ok(id)
    }

    pub fn update_task(&mut self, id: i64, input: &TaskInput) -> Result<()> {
        let tx = self.db.transaction()?;
        write_task(&tx, id, input)?;
        tx.commit()?;
        Ok(())
    }

    pub fn set_task_done(&mut self, id: i64, done: bool) -> Result<()> {
        let subject = task_subject(&self.db, id)?;
        let status = if done { Status::Done } else { Status::Todo };
        self.db.execute(SET_STATUS, params![id, status.id()])?;
        touch_subject(&self.db, subject)
    }

    /// Змінює лише термін, решта завдання лишається як є.
    pub(super) fn set_task_due(&mut self, id: i64, due: NaiveDateTime) -> Result<()> {
        let tx = self.db.transaction()?;
        let remind_hours =
            tx.query_row("SELECT remind_hours FROM tasks WHERE id = ?1", [id], |r| r.get::<_, Option<i64>>(0))?;
        let (day, time) = (due.date(), due.format("%H:%M").to_string());
        tx.execute(
            "UPDATE tasks SET due_date = ?2, due_time = ?3 WHERE id = ?1",
            params![id, day.to_string(), time],
        )?;
        skip_passed_reminder(&tx, id, Some(day), Some(&time), remind_hours)?;
        touch_subject(&tx, task_subject(&tx, id)?)?;
        tx.commit()?;
        Ok(())
    }

    pub fn set_subtask_done(&mut self, id: i64, done: bool) -> Result<()> {
        let task: i64 = self
            .db
            .query_row("SELECT task_id FROM subtasks WHERE id = ?1", [id], |r| r.get(0))
            .optional()?
            .ok_or_else(|| Error::new("Підзадачу не знайдено."))?;
        self.db.execute("UPDATE subtasks SET done = ?2 WHERE id = ?1", params![id, done])?;
        let subject = task_subject(&self.db, task)?;
        touch_subject(&self.db, subject)
    }

    /// Файли з умовою переходять у «Видалене». Завантажені роботи лишаються в темі,
    /// лише без прив'язки до завдання.
    pub fn delete_task(&mut self, id: i64) -> Result<()> {
        let folder = task_folder(&self.db, id)?;
        let dir = self.dir.clone();
        let tx = self.db.transaction()?;
        tx.execute("DELETE FROM tasks WHERE id = ?1", [id])?;
        if let (Some(root), Some(folder)) = (dir, folder) {
            files::discard(&root, &root.join(folder))?;
        }
        tx.commit()?;
        Ok(())
    }

    // ---- Файли з умовою ----

    /// Копіює файли до завдання. Оригінали лишаються на місці.
    pub fn add_task_files(&mut self, task: i64, paths: &[PathBuf]) -> Result<()> {
        let subject = task_subject(&self.db, task)?;
        let root = self.root()?.to_path_buf();
        let folder = match task_folder(&self.db, task)? {
            Some(folder) => folder,
            None => {
                let title: String =
                    self.db.query_row("SELECT title FROM tasks WHERE id = ?1", [task], |r| r.get(0))?;
                let parent = format!("{}/Завдання", subject_folder(&self.db, &root, subject)?);
                let path = files::free_folder(&root.join(&parent), &files::safe_name(&title));
                // Папку займаємо одразу, щоб завдання з такою самою назвою взяло іншу.
                std::fs::create_dir_all(&path)?;
                let folder =
                    format!("{parent}/{}", path.file_name().unwrap_or_default().to_string_lossy());
                self.db.execute("UPDATE tasks SET folder = ?2 WHERE id = ?1", params![task, folder])?;
                folder
            }
        };
        let dir = root.join(folder);
        for path in paths {
            let (name, size) = files::copy_into(path, &dir)?;
            let inserted = self.db.execute(
                "INSERT INTO task_files (task_id, name, size, added_on) VALUES (?1, ?2, ?3, ?4)",
                params![task, name, size as i64, today()],
            );
            if let Err(e) = inserted {
                let _ = std::fs::remove_file(dir.join(&name));
                return Err(e.into());
            }
        }
        touch_subject(&self.db, subject)
    }

    pub fn add_task_link(&mut self, task: i64, url: &str, name: &str) -> Result<()> {
        let subject = task_subject(&self.db, task)?;
        let (url, name) = web_link(url, name)?;
        self.db.execute(
            "INSERT INTO task_files (task_id, name, url, added_on) VALUES (?1, ?2, ?3, ?4)",
            params![task, name, url, today()],
        )?;
        touch_subject(&self.db, subject)
    }

    pub fn delete_task_file(&mut self, file: i64) -> Result<()> {
        let path = self.task_file_path(file)?;
        let root = self.root()?.to_path_buf();
        let tx = self.db.transaction()?;
        tx.execute("DELETE FROM task_files WHERE id = ?1", [file])?;
        if let Some(path) = path {
            files::discard(&root, &path)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Адреса файлу на диску; `None` — це посилання.
    pub fn task_file_path(&self, file: i64) -> Result<Option<PathBuf>> {
        let (folder, name, url): (Option<String>, String, Option<String>) = self
            .db
            .query_row(
                "SELECT t.folder, f.name, f.url
                 FROM task_files f JOIN tasks t ON t.id = f.task_id WHERE f.id = ?1",
                [file],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?
            .ok_or_else(|| Error::new("Файл не знайдено."))?;
        match (url, folder) {
            (None, Some(folder)) => Ok(Some(self.root()?.join(folder).join(name))),
            _ => Ok(None),
        }
    }
}

/// Нагадування раніше, ніж за рік, — це вже помилка введення.
pub(super) const MAX_REMIND_HOURS: i64 = 365 * 24;

fn task_folder(db: &rusqlite::Connection, id: i64) -> Result<Option<String>> {
    Ok(db
        .query_row("SELECT folder FROM tasks WHERE id = ?1", [id], |r| r.get(0))
        .optional()?
        .flatten())
}

/// День виконання ставиться один раз і зникає, якщо завдання знову відкрили.
const SET_STATUS: &str = "UPDATE tasks SET status = ?2,
    completed_on = CASE WHEN ?2 = 'done' THEN coalesce(completed_on, date('now', 'localtime')) END
    WHERE id = ?1";

fn task_subject(db: &rusqlite::Connection, id: i64) -> Result<i64> {
    db.query_row("SELECT subject_id FROM tasks WHERE id = ?1", [id], |r| r.get(0))
        .optional()?
        .ok_or_else(|| Error::new("Завдання не знайдено."))
}

fn write_task(db: &rusqlite::Connection, id: i64, input: &TaskInput) -> Result<()> {
    let title = required(&input.title, "Назва")?;
    let time = match input.due_time.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(_) if input.due_date.is_none() => {
            return Err(Error::new("Щоб указати час, вибери й дату терміну."));
        }
        Some(time) => Some(clock(time)?),
    };
    let subject = task_subject(db, id)?;
    if let Some(topic) = input.topic_id {
        let owner: Option<i64> = db
            .query_row("SELECT subject_id FROM topics WHERE id = ?1", [topic], |r| r.get(0))
            .optional()?;
        if owner != Some(subject) {
            return Err(Error::new("Ця тема належить іншому предмету."));
        }
    }
    let due_date = input.due_date.map(|d| d.to_string());
    let remind_hours = input.remind_hours.map(|h| h.clamp(0, MAX_REMIND_HOURS));
    let rescheduled = db
        .query_row(
            "SELECT 1 FROM tasks WHERE id = ?1
             AND due_date IS ?2 AND due_time IS ?3 AND remind_hours IS ?4",
            params![id, due_date, time, remind_hours],
            |_| Ok(()),
        )
        .optional()?
        .is_none();
    db.execute(
        "UPDATE tasks SET topic_id = ?2, title = ?3, description = ?4, due_date = ?5,
                due_time = ?6, priority = ?7, remind_hours = ?8
         WHERE id = ?1",
        params![
            id,
            input.topic_id,
            title,
            input.description.trim(),
            due_date,
            time,
            input.priority.clamp(0, 2),
            remind_hours
        ],
    )?;
    if rescheduled {
        skip_passed_reminder(db, id, input.due_date, time.as_deref(), remind_hours)?;
    }
    write_subtasks(db, id, &input.subtasks)?;
    db.execute(SET_STATUS, params![id, input.status.id()])?;
    touch_subject(db, subject)
}

/// Про термін, який щойно поставили, нагадувати одразу немає сенсу.
fn skip_passed_reminder(
    db: &rusqlite::Connection,
    id: i64,
    date: Option<NaiveDate>,
    time: Option<&str>,
    remind_hours: Option<i64>,
) -> Result<()> {
    let hours = remind_hours.unwrap_or(super::study::read(db)?.remind_hours);
    let passed = date
        .map(|date| remind_at(date, time, hours))
        .filter(|at| *at <= Local::now().naive_local())
        .map(stamp);
    db.execute("UPDATE tasks SET notified = ?2, seen = ?2 WHERE id = ?1", params![id, passed])?;
    Ok(())
}

fn write_subtasks(db: &rusqlite::Connection, task: i64, items: &[SubtaskInput]) -> Result<()> {
    let items: Vec<&SubtaskInput> = items.iter().filter(|i| !i.title.trim().is_empty()).collect();
    let kept = serde_json::to_string(&items.iter().filter_map(|i| i.id).collect::<Vec<_>>())?;
    db.execute(
        "DELETE FROM subtasks WHERE task_id = ?1 AND id NOT IN (SELECT value FROM json_each(?2))",
        params![task, kept],
    )?;
    for (position, item) in items.iter().enumerate() {
        let values = params![task, item.id, position as i64, item.title.trim(), item.done];
        let updated = db.execute(
            "UPDATE subtasks SET position = ?3, title = ?4, done = ?5 WHERE task_id = ?1 AND id = ?2",
            values,
        )?;
        if updated == 0 {
            db.execute(
                "INSERT INTO subtasks (task_id, position, title, done) VALUES (?1, ?2, ?3, ?4)",
                params![task, position as i64, item.title.trim(), item.done],
            )?;
        }
    }
    Ok(())
}
