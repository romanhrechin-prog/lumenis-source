//! Теми предмета, їхні сторінки .md, матеріали й виконані завдання.
//!
//! На диску тема виглядає так:
//! `Семестр/Предмет - лабораторна/04 Назва/{04 Назва.md, Матеріали/, Виконане завдання/}`.

use super::{date, files, required, Store};
use crate::lang::Lang;
use crate::{page, Error, Result};
use chrono::{Local, NaiveDate};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const TEMPLATE: &str = "Шаблони/Тема.md";

#[derive(Debug, Clone, Serialize)]
pub struct Topic {
    pub id: i64,
    pub subject_id: i64,
    pub number: i64,
    pub title: String,
    /// День заняття, на якому була тема.
    pub date: Option<NaiveDate>,
    pub done: bool,
    /// Ім'я папки й файлу .md без розширення.
    pub folder: String,
    /// Остання зміна, секунди Unix.
    pub updated_at: i64,
    pub materials: i64,
    pub works: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TopicInput {
    /// `None` — наступний вільний номер.
    pub number: Option<i64>,
    pub title: String,
    pub date: Option<NaiveDate>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Material,
    Work,
}

impl Role {
    fn id(self) -> &'static str {
        match self {
            Role::Material => "material",
            Role::Work => "work",
        }
    }

    pub(super) fn folder(self) -> &'static str {
        match self {
            Role::Material => "Матеріали",
            Role::Work => "Виконане завдання",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct TopicFile {
    pub id: i64,
    pub role: Role,
    pub name: String,
    /// Заповнено лише для посилань.
    pub url: Option<String>,
    pub size: i64,
    /// Завдання, до якого належить виконана робота.
    pub task_id: Option<i64>,
    pub added_on: NaiveDate,
    /// Файл прибрали з папки поза застосунком.
    pub missing: bool,
}

/// Наслідок збереження сторінки.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PageSave {
    /// Що тепер лежить на диску.
    pub text: String,
    /// Файл тим часом змінила інша програма; ту версію скопійовано у «Видалене».
    pub replaced: bool,
}

pub(super) fn now() -> i64 {
    Local::now().timestamp()
}

fn folder_name(number: i64, title: &str) -> String {
    format!("{number:02} {}", files::safe_name(title))
}

impl TopicInput {
    fn check(&self) -> Result<String> {
        if self.number.is_some_and(|n| !(1..=999).contains(&n)) {
            return Err(Error::new("Номер теми має бути від 1 до 999."));
        }
        // Назва стає рядком-заголовком у файлі, тож мусить бути однорядковою.
        required(&crate::text::collapse(&self.title), "Назва")
    }
}

impl Store {
    // ---- Теми ----

    pub fn topics(&self, subject: i64) -> Result<Vec<Topic>> {
        self.query_topics("subject_id = ?1", subject)
    }

    fn topic(&self, id: i64) -> Result<Topic> {
        self.query_topics("id = ?1", id)?.pop().ok_or_else(|| Error::new("Тему не знайдено."))
    }

    fn query_topics(&self, filter: &str, value: i64) -> Result<Vec<Topic>> {
        let mut query = self.db.prepare(&format!(
            "SELECT id, subject_id, number, title, date, done, folder, updated_at,
                    (SELECT count(*) FROM topic_files WHERE topic_id = topics.id AND role = 'material'),
                    (SELECT count(*) FROM topic_files WHERE topic_id = topics.id AND role = 'work')
             FROM topics WHERE {filter} ORDER BY number, id"
        ))?;
        let rows = query.query_map([value], |r| {
            Ok(Topic {
                id: r.get(0)?,
                subject_id: r.get(1)?,
                number: r.get(2)?,
                title: r.get(3)?,
                date: r.get::<_, Option<String>>(4)?.map(|_| date(r, 4)).transpose()?,
                done: r.get(5)?,
                folder: r.get(6)?,
                updated_at: r.get(7)?,
                materials: r.get(8)?,
                works: r.get(9)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Створює тему, її папку та сторінку з шаблону.
    pub fn create_topic(&mut self, subject: i64, input: &TopicInput) -> Result<i64> {
        let title = input.check()?;
        let template = self.template()?;
        let root = self.root()?.to_path_buf();
        let tx = self.db.transaction()?;
        let parent = root.join(subject_folder(&tx, &root, subject)?);
        let number = match input.number {
            Some(number) => number,
            None => tx.query_row(
                "SELECT coalesce(max(number), 0) + 1 FROM topics WHERE subject_id = ?1",
                [subject],
                |r| r.get(0),
            )?,
        };
        let folder = files::free_folder(&parent, &folder_name(number, &title));
        let name = file_name(&folder);
        tx.execute(
            "INSERT INTO topics (subject_id, number, title, date, folder, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![subject, number, title, input.date.map(|d| d.to_string()), name, now()],
        )?;
        let id = tx.last_insert_rowid();
        touch_subject(&tx, subject)?;
        files::write(&folder.join(format!("{name}.md")), &page::file("", &title, &template))?;
        tx.commit()?;
        Ok(id)
    }

    /// Змінює назву, номер і дату. Папка й файл теми перейменовуються слідом.
    pub fn update_topic(&mut self, id: i64, input: &TopicInput) -> Result<()> {
        let title = input.check()?;
        let old = self.topic(id)?;
        let number = input.number.unwrap_or(old.number);
        let from = self.topic_dir(id)?;
        let parent = from.parent().unwrap_or(&from).to_path_buf();

        let wanted = folder_name(number, &title);
        let to = if folder_name(old.number, &old.title) == wanted {
            from.clone()
        } else {
            files::free_folder(&parent, &wanted)
        };
        let name = file_name(&to);
        let tx = self.db.transaction()?;
        tx.execute(
            "UPDATE topics SET number = ?2, title = ?3, date = ?4, folder = ?5, updated_at = ?6
             WHERE id = ?1",
            params![id, number, title, input.date.map(|d| d.to_string()), name, now()],
        )?;
        touch_subject(&tx, old.subject_id)?;
        files::move_folder(&from, &to)?;
        let renamed = rename_page(&to, &old.folder, &name, &old.title, &title);
        if let Err(e) = renamed.and_then(|()| Ok(tx.commit()?)) {
            // База лишилася зі старою назвою, тож повертаємо й папку.
            let _ = rename_page(&to, &name, &old.folder, &title, &old.title);
            let _ = files::move_folder(&to, &from);
            return Err(e);
        }
        self.relink(&old.folder, &name, &to.join(format!("{name}.md")));
        Ok(())
    }

    pub fn set_topic_done(&mut self, id: i64, done: bool) -> Result<()> {
        let topic = self.topic(id)?;
        self.db.execute("UPDATE topics SET done = ?2 WHERE id = ?1", params![id, done])?;
        touch_subject(&self.db, topic.subject_id)
    }

    /// Папка теми переїжджає у «Видалене», її завдання лишаються без теми.
    pub fn delete_topic(&mut self, id: i64) -> Result<()> {
        let folder = self.topic_dir(id)?;
        let root = self.root()?.to_path_buf();
        let tx = self.db.transaction()?;
        tx.execute("DELETE FROM topics WHERE id = ?1", [id])?;
        files::discard(&root, &folder)?;
        tx.commit()?;
        Ok(())
    }

    /// Повна адреса папки теми.
    pub fn topic_dir(&self, id: i64) -> Result<PathBuf> {
        let (subject, topic): (String, String) = self
            .db
            .query_row(
                "SELECT s.folder, t.folder FROM topics t JOIN subjects s ON s.id = t.subject_id
                 WHERE t.id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or_else(|| Error::new("Тему не знайдено."))?;
        Ok(self.root()?.join(subject).join(topic))
    }

    // ---- Сторінка .md ----

    pub fn page(&self, topic: i64) -> Result<String> {
        let path = self.page_path(topic)?;
        match files::read(&path)? {
            Some(file) => Ok(page::body(&file)),
            None => self.template(),
        }
    }

    /// Зберігає сторінку. `base` — текст, з якого почалося редагування: якщо на диску
    /// вже щось інше, та версія спершу копіюється у «Видалене», щоб нічого не зникло.
    pub fn save_page(&mut self, topic: i64, text: &str, base: &str) -> Result<PageSave> {
        let replaced = self.page(topic)? != base;
        let Topic { title, subject_id, .. } = self.topic(topic)?;
        let path = self.page_path(topic)?;
        let previous = files::read(&path)?.unwrap_or_default();
        if replaced {
            files::keep_copy(self.root()?, &path)?;
        }
        files::write(&path, &page::file(&previous, &title, text))?;
        self.touch_topic(topic, subject_id)?;
        self.wrote("topic", topic)?;
        Ok(PageSave { text: page::complete(text), replaced })
    }

    pub(super) fn page_path(&self, topic: i64) -> Result<PathBuf> {
        let dir = self.topic_dir(topic)?;
        Ok(dir.join(format!("{}.md", file_name(&dir))))
    }

    // ---- Шаблон ----

    pub fn template(&self) -> Result<String> {
        let saved = files::read(&self.root()?.join(TEMPLATE))?;
        Ok(page::complete(&saved.unwrap_or_else(|| page::default_template(Lang::current()))))
    }

    /// Діє на нові теми. Порожній текст повертає початковий шаблон.
    pub fn save_template(&mut self, text: &str) -> Result<()> {
        let text = if text.trim().is_empty() { &page::default_template(Lang::current()) } else { text };
        files::write(&self.root()?.join(TEMPLATE), &page::complete(text))
    }

    // ---- Матеріали й виконані роботи ----

    pub fn topic_files(&self, topic: i64) -> Result<Vec<TopicFile>> {
        let dir = self.topic_dir(topic)?;
        let mut query = self.db.prepare(
            "SELECT id, role = 'work', name, url, size, task_id, added_on
             FROM topic_files WHERE topic_id = ?1 ORDER BY id",
        )?;
        let rows = query.query_map([topic], |r| {
            let role = if r.get(1)? { Role::Work } else { Role::Material };
            let name: String = r.get(2)?;
            let url: Option<String> = r.get(3)?;
            Ok(TopicFile {
                id: r.get(0)?,
                role,
                missing: url.is_none() && !dir.join(role.folder()).join(&name).exists(),
                name,
                url,
                size: r.get(4)?,
                task_id: r.get(5)?,
                added_on: date(r, 6)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Копіює файли в папку теми. Оригінали лишаються на місці.
    pub fn add_files(
        &mut self,
        topic: i64,
        role: Role,
        task: Option<i64>,
        paths: &[PathBuf],
    ) -> Result<()> {
        let subject = self.topic(topic)?.subject_id;
        let dir = self.topic_dir(topic)?.join(role.folder());
        for path in paths {
            let (name, size) = files::copy_into(path, &dir)?;
            let inserted = self.db.execute(
                "INSERT INTO topic_files (topic_id, role, name, size, task_id, added_on)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![topic, role.id(), name, size as i64, task, today()],
            );
            if let Err(e) = inserted {
                let _ = std::fs::remove_file(dir.join(&name));
                return Err(e.into());
            }
        }
        self.touch_topic(topic, subject)
    }

    pub fn add_link(&mut self, topic: i64, url: &str, name: &str) -> Result<()> {
        let subject = self.topic(topic)?.subject_id;
        let (url, name) = web_link(url, name)?;
        self.db.execute(
            "INSERT INTO topic_files (topic_id, role, name, url, added_on)
             VALUES (?1, 'material', ?2, ?3, ?4)",
            params![topic, name, url, today()],
        )?;
        self.touch_topic(topic, subject)
    }

    /// Прив'язує виконану роботу до завдання або відв'язує.
    pub fn set_file_task(&mut self, file: i64, task: Option<i64>) -> Result<()> {
        self.db.execute("UPDATE topic_files SET task_id = ?2 WHERE id = ?1", params![file, task])?;
        Ok(())
    }

    pub fn delete_file(&mut self, file: i64) -> Result<()> {
        let path = self.file_path(file)?;
        let root = self.root()?.to_path_buf();
        let tx = self.db.transaction()?;
        tx.execute("DELETE FROM topic_files WHERE id = ?1", [file])?;
        if let Some(path) = path {
            files::discard(&root, &path)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Адреса файлу на диску; `None` — це посилання.
    pub fn file_path(&self, file: i64) -> Result<Option<PathBuf>> {
        let (topic, work, name, url): (i64, bool, String, Option<String>) = self
            .db
            .query_row(
                "SELECT topic_id, role = 'work', name, url FROM topic_files WHERE id = ?1",
                [file],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?
            .ok_or_else(|| Error::new("Файл не знайдено."))?;
        if url.is_some() {
            return Ok(None);
        }
        let role = if work { Role::Work } else { Role::Material };
        Ok(Some(self.topic_dir(topic)?.join(role.folder()).join(name)))
    }

    fn touch_topic(&self, topic: i64, subject: i64) -> Result<()> {
        self.db.execute("UPDATE topics SET updated_at = ?2 WHERE id = ?1", params![topic, now()])?;
        touch_subject(&self.db, subject)
    }
}

/// Приймає лише веб-адреси, щоб посилання не могло запустити щось на комп'ютері.
pub fn web_address(url: &str) -> Result<String> {
    let url = url.trim();
    let url = if url.contains("://") { url.to_string() } else { format!("https://{url}") };
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"));
    match rest {
        Some(rest) if !rest.is_empty() && !url.contains(char::is_whitespace) => Ok(url),
        _ => Err(Error::new("Адреса має виглядати як https://example.com.")),
    }
}

/// Адреса й підпис посилання; без підпису показуємо саму адресу.
pub(super) fn web_link(url: &str, name: &str) -> Result<(String, String)> {
    let url = web_address(url)?;
    let name = match name.trim() {
        "" => url.split_once("://").map_or(url.as_str(), |(_, rest)| rest).trim_end_matches('/'),
        name => name,
    };
    let name = name.to_string();
    Ok((url, name))
}

pub(super) fn today() -> String {
    Local::now().date_naive().to_string()
}

fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

fn rename_page(dir: &Path, old: &str, new: &str, old_title: &str, title: &str) -> Result<()> {
    let from = dir.join(format!("{old}.md"));
    let to = dir.join(format!("{new}.md"));
    let Some(text) = files::read(&from)? else { return Ok(()) };
    if old_title != title {
        files::write(&from, &page::file(&text, title, &page::body(&text)))?;
    }
    if from != to {
        std::fs::rename(from, to)?;
    }
    Ok(())
}

pub(super) fn touch_subject(db: &Connection, subject: i64) -> Result<()> {
    db.execute("UPDATE subjects SET updated_at = CURRENT_TIMESTAMP WHERE id = ?1", [subject])?;
    Ok(())
}

/// Папка предмета відносно папки даних. Обирається один раз, разом із першим файлом.
pub(super) fn subject_folder(db: &Connection, root: &Path, subject: i64) -> Result<String> {
    let (folder, name, kind, semester): (Option<String>, String, String, String) = db
        .query_row(
            "SELECT s.folder, s.name, s.kind, m.name
             FROM subjects s JOIN semesters m ON m.id = s.semester_id WHERE s.id = ?1",
            [subject],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?
        .ok_or_else(|| Error::new("Предмет не знайдено."))?;
    if let Some(folder) = folder {
        return Ok(folder);
    }
    let kind = match kind.as_str() {
        "lecture" => "лекція",
        "lab" => "лабораторна",
        "exercise" => "вправи",
        "workshop" => "воркшоп",
        "language" => "лекторат",
        _ => "інше",
    };
    let semester = files::safe_name(&semester);
    let path = files::free_folder(
        &root.join(&semester),
        &format!("{} - {kind}", files::safe_name(&name)),
    );
    let folder = format!("{semester}/{}", file_name(&path));
    db.execute("UPDATE subjects SET folder = ?2 WHERE id = ?1", params![subject, folder])?;
    Ok(folder)
}
