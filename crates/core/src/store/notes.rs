//! Нотатки: кожна — окремий файл .md у папці «Нотатки» предмета або семестру.
//!
//! У базі лише назва, місце й час. Текст і теги завжди читаються з файлу, тож зміни,
//! зроблені в Obsidian, видно одразу.

use super::topics::{now, subject_folder, touch_subject, PageSave};
use super::{files, required, Store};
use crate::text::{excerpt, fold, matches, words};
use crate::{page, Error, Result};
use regex::{Captures, Regex, RegexBuilder};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const FOLDER: &str = "Нотатки";
/// Спільна для всіх нотаток, щоб вставлене зображення не губилося, коли нотатку перенесли.
const ATTACHMENTS: &str = "Вкладення";

#[derive(Debug, Clone, Serialize)]
pub struct Note {
    pub id: i64,
    pub semester_id: i64,
    pub subject_id: Option<i64>,
    /// Назва й тип предмета, щоб показувати нотатки з інших семестрів.
    pub subject: Option<String>,
    pub subject_kind: Option<String>,
    pub title: String,
    /// Ім'я файлу без .md; саме його пишуть у `[[…]]`.
    pub file: String,
    pub tags: Vec<String>,
    pub excerpt: String,
    /// Остання зміна, секунди Unix.
    pub updated_at: i64,
    /// Файл прибрали поза застосунком.
    pub missing: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NoteInput {
    pub title: String,
    pub subject_id: Option<i64>,
    pub tags: Vec<String>,
}

/// Сторінка, на яку можна послатися через `[[…]]`.
#[derive(Debug, Clone, Serialize)]
pub struct LinkTarget {
    pub semester_id: i64,
    pub subject_id: Option<i64>,
    pub subject: Option<String>,
    pub subject_kind: Option<String>,
    /// Заповнено одне з двох.
    pub note_id: Option<i64>,
    pub topic_id: Option<i64>,
    pub file: String,
    pub title: String,
}

/// Рядок таблиці разом із вмістом файлу.
pub(super) struct Loaded {
    pub note: Note,
    pub text: String,
}

struct Place {
    semester: i64,
    subject: Option<i64>,
    title: String,
    path: String,
}

fn stem(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.strip_suffix(".md").unwrap_or(name).to_string()
}

/// `[[Назва` перед кінцем посилання, розділом `#` чи підписом `|`.
fn link_pattern(name: &str) -> Option<Regex> {
    RegexBuilder::new(&format!(r"\[\[\s*{}\s*(\]\]|\||#)", regex::escape(name)))
        .case_insensitive(true)
        .build()
        .ok()
}

impl NoteInput {
    fn title(&self) -> Result<String> {
        required(&crate::text::collapse(&self.title), "Назва")
    }
}

impl Store {
    /// Нотатки всіх семестрів, останні змінені перші. Порожній запит — усі.
    pub fn notes(&self, query: &str) -> Result<Vec<Note>> {
        let words = words(query);
        Ok(self
            .load_notes()?
            .into_iter()
            .filter(|n| {
                let Note { title, tags, .. } = &n.note;
                matches(&format!("{title} {} {}", tags.join(" "), n.text), &words)
            })
            .map(|n| n.note)
            .collect())
    }

    pub(super) fn load_notes(&self) -> Result<Vec<Loaded>> {
        let mut query = self.db.prepare(
            "SELECT n.id, n.semester_id, n.subject_id, s.name, n.title, n.path, n.updated_at, s.kind
             FROM notes n LEFT JOIN subjects s ON s.id = n.subject_id
             ORDER BY n.updated_at DESC, n.id DESC",
        )?;
        let mut rows = query.query([])?;
        let mut notes = Vec::new();
        while let Some(r) = rows.next()? {
            let path: String = r.get(5)?;
            // Один нечитабельний файл не повинен ховати решту нотаток.
            let file = files::read(&self.root()?.join(&path)).unwrap_or_default();
            let text = file.as_deref().map(page::text).unwrap_or_default();
            notes.push(Loaded {
                note: Note {
                    id: r.get(0)?,
                    semester_id: r.get(1)?,
                    subject_id: r.get(2)?,
                    subject: r.get(3)?,
                    subject_kind: r.get(7)?,
                    title: r.get(4)?,
                    file: stem(&path),
                    tags: file.as_deref().map(page::tags).unwrap_or_default(),
                    excerpt: excerpt(&text),
                    updated_at: r.get(6)?,
                    missing: file.is_none(),
                },
                text,
            });
        }
        Ok(notes)
    }

    pub fn create_note(&mut self, semester: i64, input: &NoteInput, text: &str) -> Result<i64> {
        let title = input.title()?;
        let folder = self.notes_folder(semester, input.subject_id)?;
        let root = self.root()?.to_path_buf();
        let name = files::free_name(&root.join(&folder), &format!("{}.md", files::safe_name(&title)));
        let path = format!("{folder}/{name}");
        let tx = self.db.transaction()?;
        tx.execute(
            "INSERT INTO notes (semester_id, subject_id, title, path, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
            params![semester, input.subject_id, title, path, now()],
        )?;
        let id = tx.last_insert_rowid();
        if let Some(subject) = input.subject_id {
            touch_subject(&tx, subject)?;
        }
        let file = page::with_tags(&page::note("", &title, text), &page::clean_tags(&input.tags));
        files::write(&root.join(path), &file)?;
        tx.commit()?;
        Ok(id)
    }

    /// Змінює назву, предмет і теги. Файл перейменовується або переїжджає слідом,
    /// а посилання `[[…]]` на нього в інших сторінках оновлюються.
    pub fn update_note(&mut self, id: i64, input: &NoteInput) -> Result<()> {
        let title = input.title()?;
        let old = self.note_place(id)?;
        let root = self.root()?.to_path_buf();
        let from = root.join(&old.path);
        let same_name = files::safe_name(&title) == files::safe_name(&old.title);
        let path = if same_name && old.subject == input.subject_id {
            old.path.clone()
        } else {
            let folder = self.notes_folder(old.semester, input.subject_id)?;
            let wanted = if same_name { stem(&old.path) } else { files::safe_name(&title) };
            let name = files::free_name(&root.join(&folder), &format!("{wanted}.md"));
            format!("{folder}/{name}")
        };
        let to = root.join(&path);
        let previous = files::read(&from)?;
        let text = previous.as_deref().map(page::text).unwrap_or_default();
        let file = page::note(previous.as_deref().unwrap_or_default(), &title, &text);

        let tx = self.db.transaction()?;
        tx.execute(
            "UPDATE notes SET title = ?2, subject_id = ?3, path = ?4, updated_at = ?5 WHERE id = ?1",
            params![id, title, input.subject_id, path, now()],
        )?;
        for subject in [old.subject, input.subject_id].into_iter().flatten() {
            touch_subject(&tx, subject)?;
        }
        // Спершу новий файл, тоді база, і лише потім зникає старий: збій нічого не губить.
        files::write(&to, &page::with_tags(&file, &page::clean_tags(&input.tags)))?;
        if let Err(e) = tx.commit() {
            if from != to {
                let _ = std::fs::remove_file(&to);
            }
            return Err(e.into());
        }
        if from != to {
            let _ = std::fs::remove_file(&from);
            self.relink(&stem(&old.path), &stem(&path), &to);
        }
        Ok(())
    }

    /// Файл переходить у «Видалене».
    pub fn delete_note(&mut self, id: i64) -> Result<()> {
        let root = self.root()?.to_path_buf();
        let path = root.join(self.note_place(id)?.path);
        let tx = self.db.transaction()?;
        tx.execute("DELETE FROM notes WHERE id = ?1", [id])?;
        files::discard(&root, &path)?;
        tx.commit()?;
        Ok(())
    }

    pub fn note_text(&self, id: i64) -> Result<String> {
        let path = self.root()?.join(self.note_place(id)?.path);
        Ok(files::read(&path)?.as_deref().map(page::text).unwrap_or_default())
    }

    /// Зберігає текст так само, як `save_page` сторінку теми.
    pub fn save_note(&mut self, id: i64, text: &str, base: &str) -> Result<PageSave> {
        let note = self.note_place(id)?;
        let path = self.root()?.join(&note.path);
        let previous = files::read(&path)?;
        let replaced = previous.as_deref().is_some_and(|file| page::text(file) != base);
        if replaced {
            files::keep_copy(self.root()?, &path)?;
        }
        files::write(&path, &page::note(previous.as_deref().unwrap_or_default(), &note.title, text))?;
        self.db.execute("UPDATE notes SET updated_at = ?2 WHERE id = ?1", params![id, now()])?;
        self.wrote("note", id)?;
        if let Some(subject) = note.subject {
            touch_subject(&self.db, subject)?;
        }
        Ok(PageSave { text: page::normalize(text), replaced })
    }

    // ---- Вкладення ----

    /// Копіює файли у «Вкладення» й повертає імена для `![[…]]`.
    pub fn attach(&self, paths: &[PathBuf]) -> Result<Vec<String>> {
        let dir = self.root()?.join(ATTACHMENTS);
        paths
            .iter()
            .map(|path| Ok(files::copy_as(path, &dir, files::linkable_name)?.0))
            .collect()
    }

    pub fn attachment_path(&self, name: &str) -> Result<PathBuf> {
        if name.contains(['/', '\\']) || name == ".." {
            return Err(Error::new("Вкладення мають лежати в папці «Вкладення»."));
        }
        Ok(self.root()?.join(ATTACHMENTS).join(name))
    }

    // ---- Посилання між сторінками ----

    pub fn link_targets(&self) -> Result<Vec<LinkTarget>> {
        let mut query = self.db.prepare(
            "SELECT n.semester_id, n.subject_id, s.name, n.id, NULL, n.path, n.title, s.kind
             FROM notes n LEFT JOIN subjects s ON s.id = n.subject_id
             UNION ALL
             SELECT s.semester_id, s.id, s.name, NULL, t.id, t.folder, t.title, s.kind
             FROM topics t JOIN subjects s ON s.id = t.subject_id
             ORDER BY 7",
        )?;
        let rows = query.query_map([], |r| {
            Ok(LinkTarget {
                semester_id: r.get(0)?,
                subject_id: r.get(1)?,
                subject: r.get(2)?,
                subject_kind: r.get(7)?,
                note_id: r.get(3)?,
                topic_id: r.get(4)?,
                file: stem(&r.get::<_, String>(5)?),
                title: r.get(6)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Оновлює `[[old]]` на `[[new]]` в усіх сторінках, крім самої перейменованої.
    /// Сторінку вже перейменовано, тож недоступний файл тут не вважається помилкою.
    pub(super) fn relink(&self, old: &str, new: &str, renamed: &Path) {
        if old == new {
            return;
        }
        let Ok(targets) = self.link_targets() else { return };
        // Інша сторінка досі має це ім'я: посилання може вести на неї.
        if targets.iter().any(|t| fold(&t.file) == fold(old)) {
            return;
        }
        let Some(link) = link_pattern(old) else { return };
        for target in &targets {
            let path = match (target.note_id, target.topic_id) {
                (Some(id), _) => self.note_place(id).and_then(|n| Ok(self.root()?.join(n.path))),
                (_, Some(id)) => self.page_path(id),
                _ => continue,
            };
            let Ok(path) = path else { continue };
            if path == renamed {
                continue;
            }
            if let Ok(Some(text)) = files::read(&path) {
                let changed = link.replace_all(&text, |c: &Captures| format!("[[{new}{}", &c[1]));
                if changed != text {
                    let _ = files::write(&path, &changed);
                }
            }
        }
    }

    // ---- Внутрішнє ----

    fn note_place(&self, id: i64) -> Result<Place> {
        self.db
            .query_row(
                "SELECT semester_id, subject_id, title, path FROM notes WHERE id = ?1",
                [id],
                |r| {
                    Ok(Place {
                        semester: r.get(0)?,
                        subject: r.get(1)?,
                        title: r.get(2)?,
                        path: r.get(3)?,
                    })
                },
            )
            .optional()?
            .ok_or_else(|| Error::new("Нотатку не знайдено."))
    }

    fn notes_folder(&self, semester: i64, subject: Option<i64>) -> Result<String> {
        let name = self.semester(semester)?.name;
        let Some(subject) = subject else {
            return Ok(format!("{}/{FOLDER}", files::safe_name(&name)));
        };
        let owner: Option<i64> = self
            .db
            .query_row("SELECT semester_id FROM subjects WHERE id = ?1", [subject], |r| r.get(0))
            .optional()?;
        if owner != Some(semester) {
            return Err(Error::new("Цей предмет належить іншому семестру."));
        }
        Ok(format!("{}/{FOLDER}", subject_folder(&self.db, self.root()?, subject)?))
    }

    /// Файли нотаток семестру, що не належать жодному предмету.
    pub(super) fn loose_notes(&self, semester: i64) -> Result<Vec<PathBuf>> {
        let mut query = self
            .db
            .prepare("SELECT path FROM notes WHERE semester_id = ?1 AND subject_id IS NULL")?;
        let paths: Vec<String> =
            query.query_map([semester], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        let root = self.root()?;
        Ok(paths.into_iter().map(|p| root.join(p)).collect())
    }
}
