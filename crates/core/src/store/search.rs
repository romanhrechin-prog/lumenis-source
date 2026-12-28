//! Пошук за предметами, темами, завданнями, нотатками й подіями всіх семестрів.

use super::{files, Store};
use crate::text::{fold, matches, plain_line, shorten, words};
use crate::{page, Result};
use chrono::Local;
use serde::Serialize;
use std::collections::HashSet;

/// Скільки результатів показувати в кожній групі.
const LIMIT: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum HitKind {
    Subject,
    Topic,
    Task,
    Note,
    Event,
}

#[derive(Debug, Clone, Serialize)]
pub struct Hit {
    pub kind: HitKind,
    pub id: i64,
    pub semester_id: i64,
    pub subject_id: Option<i64>,
    pub subject: Option<String>,
    /// Тип предмета або самої події.
    pub subject_kind: Option<String>,
    pub title: String,
    /// Рядок тексту, у якому знайдено слова, якщо їх немає в назві.
    pub excerpt: String,
    /// День події або термін завдання.
    pub date: Option<String>,
    pub color: Option<i64>,
}

/// Менше — вище у списку: назва починається із запиту, містить його, решта.
fn rank(title: &str, query: &str, words: &[String]) -> u8 {
    match fold(title) {
        t if t.starts_with(query) => 0,
        t if words.iter().all(|w| t.contains(w.as_str())) => 1,
        _ => 2,
    }
}

/// Рядок, де найбільше слів запиту.
fn found_line(text: &str, words: &[String]) -> String {
    let count = |line: &str| {
        let line = fold(line);
        words.iter().filter(|w| line.contains(w.as_str())).count()
    };
    let mut best = (0, "");
    for line in text.lines() {
        let n = count(line);
        if n > best.0 {
            best = (n, line);
        }
    }
    shorten(&plain_line(best.1), 140)
}

impl Store {
    /// Групи йдуть у порядку `HitKind`, у кожній найточніші збіги перші.
    pub fn search(&self, query: &str) -> Result<Vec<Hit>> {
        let words = words(query);
        if words.is_empty() {
            return Ok(Vec::new());
        }
        let mut hits = Vec::new();
        for mut group in [
            self.find_subjects(&words)?,
            self.find_topics(&words)?,
            self.find_tasks(&words)?,
            self.find_notes(&words)?,
            self.find_events(&words)?,
        ] {
            let query = words.join(" ");
            group.sort_by_key(|hit| rank(&hit.title, &query, &words));
            hits.extend(group.into_iter().take(LIMIT));
        }
        Ok(hits)
    }

    fn find_subjects(&self, words: &[String]) -> Result<Vec<Hit>> {
        let mut query = self.db.prepare(
            "SELECT s.id, s.semester_id, s.name, s.teacher, s.color, s.kind
             FROM subjects s JOIN semesters m ON m.id = s.semester_id
             ORDER BY m.active DESC, m.start_date DESC, s.name, s.kind",
        )?;
        let mut rows = query.query([])?;
        let mut hits = Vec::new();
        while let Some(r) = rows.next()? {
            let (id, name, teacher): (i64, String, String) = (r.get(0)?, r.get(2)?, r.get(3)?);
            if matches(&format!("{name} {teacher}"), words) {
                hits.push(Hit {
                    kind: HitKind::Subject,
                    id,
                    semester_id: r.get(1)?,
                    subject_id: Some(id),
                    subject: None,
                    subject_kind: r.get(5)?,
                    title: name,
                    excerpt: teacher,
                    date: None,
                    color: r.get(4)?,
                });
            }
        }
        Ok(hits)
    }

    fn find_topics(&self, words: &[String]) -> Result<Vec<Hit>> {
        let mut query = self.db.prepare(
            "SELECT t.id, s.semester_id, s.id, s.name, t.title, s.color, t.folder, s.folder, s.kind
             FROM topics t JOIN subjects s ON s.id = t.subject_id ORDER BY t.updated_at DESC",
        )?;
        let mut rows = query.query([])?;
        let mut hits = Vec::new();
        while let Some(r) = rows.next()? {
            let title: String = r.get(4)?;
            let (topic, subject): (String, String) = (r.get(6)?, r.get(7)?);
            let path = self.root()?.join(subject).join(&topic).join(format!("{topic}.md"));
            let text = files::read(&path).unwrap_or_default().map(|f| page::text(&f)).unwrap_or_default();
            if let Some(excerpt) = found(&title, &text, words) {
                hits.push(Hit {
                    kind: HitKind::Topic,
                    id: r.get(0)?,
                    semester_id: r.get(1)?,
                    subject_id: r.get(2)?,
                    subject: r.get(3)?,
                    subject_kind: r.get(8)?,
                    title,
                    excerpt,
                    date: None,
                    color: r.get(5)?,
                });
            }
        }
        Ok(hits)
    }

    fn find_tasks(&self, words: &[String]) -> Result<Vec<Hit>> {
        let mut query = self.db.prepare(
            "SELECT t.id, s.semester_id, s.id, s.name, t.title, s.color, t.due_date, t.description,
                    coalesce((SELECT group_concat(name, char(10)) FROM task_files WHERE task_id = t.id), ''),
                    s.kind
             FROM tasks t JOIN subjects s ON s.id = t.subject_id
             ORDER BY t.status = 'done', t.due_date IS NULL, t.due_date, t.id",
        )?;
        let mut rows = query.query([])?;
        let mut hits = Vec::new();
        while let Some(r) = rows.next()? {
            let title: String = r.get(4)?;
            let text = format!("{}\n{}", r.get::<_, String>(7)?, r.get::<_, String>(8)?);
            if let Some(excerpt) = found(&title, &text, words) {
                hits.push(Hit {
                    kind: HitKind::Task,
                    id: r.get(0)?,
                    semester_id: r.get(1)?,
                    subject_id: r.get(2)?,
                    subject: r.get(3)?,
                    subject_kind: r.get(9)?,
                    title,
                    excerpt,
                    date: r.get(6)?,
                    color: r.get(5)?,
                });
            }
        }
        Ok(hits)
    }

    fn find_notes(&self, words: &[String]) -> Result<Vec<Hit>> {
        let hit = |loaded: super::notes::Loaded| {
            let note = loaded.note;
            let names = format!("{} {}", note.title, note.tags.join(" "));
            Some(Hit {
                kind: HitKind::Note,
                id: note.id,
                semester_id: note.semester_id,
                subject_id: note.subject_id,
                excerpt: found(&names, &loaded.text, words)?,
                subject: note.subject,
                subject_kind: note.subject_kind,
                title: note.title,
                date: None,
                color: None,
            })
        };
        Ok(self.load_notes()?.into_iter().filter_map(hit).collect())
    }

    /// Те саме заняття трапляється багато разів, тож показуємо найближче майбутнє,
    /// а якщо їх уже немає — останнє минуле.
    fn find_events(&self, words: &[String]) -> Result<Vec<Hit>> {
        let today = Local::now().date_naive().to_string();
        let mut query = self.db.prepare(
            "SELECT e.id, e.semester_id, e.subject_id, e.date, s.color, e.kind, e.room, e.teacher, e.note,
                    CASE WHEN e.source = 'import' AND NOT e.edited THEN coalesce(s.name, e.title) ELSE e.title END
             FROM events e LEFT JOIN subjects s ON s.id = e.subject_id
             ORDER BY e.date < ?1, abs(julianday(e.date) - julianday(?1)), e.start_time",
        )?;
        let mut rows = query.query([&today])?;
        let mut hits = Vec::new();
        let mut seen = HashSet::new();
        while let Some(r) = rows.next()? {
            let title: String = r.get(9)?;
            let kind: String = r.get(5)?;
            let (room, teacher, note): (String, String, String) = (r.get(6)?, r.get(7)?, r.get(8)?);
            if !matches(&format!("{title} {room} {teacher} {note}"), words) {
                continue;
            }
            let semester_id: i64 = r.get(1)?;
            if !seen.insert((semester_id, fold(&title), kind)) {
                continue;
            }
            let excerpt = if matches(&title, words) {
                String::new()
            } else {
                found_line(&[room, teacher, note].join("\n"), words)
            };
            hits.push(Hit {
                kind: HitKind::Event,
                id: r.get(0)?,
                semester_id,
                subject_id: r.get(2)?,
                subject: None,
                subject_kind: r.get(5)?,
                title,
                excerpt,
                date: r.get(3)?,
                color: r.get(4)?,
            });
        }
        Ok(hits)
    }
}

/// `None` — слів немає; порожній рядок — усі вони в назві.
fn found(title: &str, text: &str, words: &[String]) -> Option<String> {
    if matches(title, words) {
        return Some(String::new());
    }
    matches(&format!("{title}\n{text}"), words).then(|| found_line(text, words))
}
