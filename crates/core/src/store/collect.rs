//! Усі файли предмета разом: з тем, завдань і нотаток, і їх копіювання в папку користувача.

use super::topics::subject_folder;
use super::{files, Role, Store};
use crate::{Error, Result};
use regex::Regex;
use serde::Serialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Material,
    Work,
    /// Умова завдання.
    Task,
    /// Вкладення нотатки або сторінки теми.
    Note,
}

#[derive(Debug, Clone, Serialize)]
pub struct SubjectFile {
    pub source: Source,
    /// Номер у базі; у вкладень його немає, їх знаходять за іменем.
    pub id: Option<i64>,
    pub name: String,
    /// Заповнено лише для посилань.
    pub url: Option<String>,
    pub size: i64,
    pub missing: bool,
    pub topic_id: Option<i64>,
    /// Назва теми, завдання або нотатки.
    pub place: String,
    #[serde(skip)]
    path: PathBuf,
    /// Куди покласти копію всередині вибраної папки.
    #[serde(skip)]
    folder: String,
}

/// Наслідок збереження.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Collected {
    pub folder: PathBuf,
    pub copied: usize,
    /// Файли, яких уже немає на диску.
    pub missing: usize,
}

/// Готовий список копіювання: база для нього вже не потрібна.
pub struct Collection {
    files: Vec<SubjectFile>,
    folder: PathBuf,
}

/// Імена з `![[файл]]` або `![[файл|підпис]]`.
fn embedded(text: &str) -> Vec<String> {
    let pattern = Regex::new(r"!\[\[([^\[\]\n|]+)(?:\|[^\[\]\n]*)?\]\]").expect("правильний вираз");
    pattern.captures_iter(text).map(|c| c[1].trim().to_string()).collect()
}

impl Store {
    /// Файли предмета: теми за порядком, тоді завдання й нотатки.
    pub fn subject_files(&self, subject: i64) -> Result<Vec<SubjectFile>> {
        let mut found = Vec::new();
        // Одне вкладення може бути в кількох нотатках.
        let mut seen = HashSet::new();
        for topic in self.topics(subject)? {
            let place = format!("Тема {} · {}", topic.number, topic.title);
            let dir = self.topic_dir(topic.id)?;
            for file in self.topic_files(topic.id)? {
                let role = file.role.folder();
                found.push(SubjectFile {
                    source: if file.role == Role::Work { Source::Work } else { Source::Material },
                    id: Some(file.id),
                    path: dir.join(role).join(&file.name),
                    folder: format!("{}/{role}", topic.folder),
                    name: file.name,
                    url: file.url,
                    size: file.size,
                    missing: file.missing,
                    topic_id: Some(topic.id),
                    place: place.clone(),
                });
            }
            // Одна нечитабельна сторінка не повинна ховати решту файлів.
            let text = files::read(&self.page_path(topic.id)?).ok().flatten().unwrap_or_default();
            self.add_embedded(&mut found, &mut seen, &text, &place, Some(topic.id))?;
        }

        let mut query = self.db.prepare(
            "SELECT f.id, f.name, f.url, f.size, t.topic_id, t.title
             FROM task_files f JOIN tasks t ON t.id = f.task_id WHERE t.subject_id = ?1 ORDER BY t.id, f.id",
        )?;
        let rows = query.query_map([subject], |r| {
            Ok(SubjectFile {
                source: Source::Task,
                id: Some(r.get(0)?),
                name: r.get(1)?,
                url: r.get(2)?,
                size: r.get(3)?,
                missing: false,
                topic_id: r.get(4)?,
                place: r.get(5)?,
                path: PathBuf::new(),
                folder: String::new(),
            })
        })?;
        for file in rows.collect::<rusqlite::Result<Vec<_>>>()? {
            let path = self.task_file_path(file.id.unwrap_or_default())?;
            found.push(SubjectFile {
                missing: path.as_ref().is_some_and(|p| !p.exists()),
                path: path.unwrap_or_default(),
                folder: format!("Завдання/{}", files::safe_name(&file.place)),
                ..file
            });
        }

        for note in self.load_notes()?.into_iter().filter(|n| n.note.subject_id == Some(subject)) {
            self.add_embedded(&mut found, &mut seen, &note.text, &note.note.title, None)?;
        }
        Ok(found)
    }

    fn add_embedded(
        &self,
        found: &mut Vec<SubjectFile>,
        seen: &mut HashSet<String>,
        text: &str,
        place: &str,
        topic_id: Option<i64>,
    ) -> Result<()> {
        for name in embedded(text) {
            let Ok(path) = self.attachment_path(&name) else { continue };
            let size = std::fs::metadata(&path).ok().filter(|m| m.is_file()).map(|m| m.len() as i64);
            // Obsidian так само вставляє й цілі нотатки, а в них розширення немає.
            if (size.is_none() && !name.contains('.')) || !seen.insert(name.clone()) {
                continue;
            }
            found.push(SubjectFile {
                source: Source::Note,
                id: None,
                name,
                url: None,
                size: size.unwrap_or_default(),
                missing: size.is_none(),
                topic_id,
                place: place.to_string(),
                path,
                folder: "Нотатки".into(),
            });
        }
        Ok(())
    }

    /// Готує копіювання файлів предмета в нову папку всередині `target`.
    pub fn collect(&self, subject: i64, target: &Path) -> Result<Collection> {
        let root = self.root()?;
        let inside = |root: &Path| target.starts_with(root);
        if inside(root) || root.canonicalize().is_ok_and(|root| inside(&root)) {
            return Err(Error::new("Вибери папку поза папкою даних Lumenis: у ній ці файли вже є."));
        }
        let own = subject_folder(&self.db, root, subject)?;
        let name = own.rsplit('/').next().unwrap_or(&own);
        Ok(Collection { files: self.subject_files(subject)?, folder: files::free_folder(target, name) })
    }
}

impl Collection {
    /// Наявні файли не перезаписуються: папка завжди нова, а однакові імена отримують номер.
    pub fn save(self) -> Result<Collected> {
        let (present, missing): (Vec<_>, Vec<_>) =
            self.files.iter().filter(|f| f.url.is_none()).partition(|f| f.path.is_file());
        if present.is_empty() {
            return Err(Error::new("Немає файлів, які можна зберегти."));
        }
        for file in &present {
            files::copy_into(&file.path, &self.folder.join(&file.folder))?;
        }
        Ok(Collected { folder: self.folder, copied: present.len(), missing: missing.len() })
    }
}

/// Копіює один файл туди, куди вказав користувач. Заміну наявного підтверджує системне вікно.
pub fn save_copy(source: &Path, target: &Path) -> Result<()> {
    // Копіювання файлу на самого себе стерло б його вміст.
    if let (Ok(a), Ok(b)) = (source.canonicalize(), target.canonicalize()) {
        if a == b {
            return Err(Error::new("Це той самий файл. Вибери інше місце або назву."));
        }
    }
    std::fs::copy(source, target)
        .map(|_| ())
        .map_err(|e| Error::new(format!("Не вдалося зберегти {}: {e}", target.display())))
}
