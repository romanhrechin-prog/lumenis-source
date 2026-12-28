//! Таймер фокусу й збережені сесії. Коротші за п'ять хвилин не зберігаються.

use super::topics::touch_subject;
use super::Store;
use crate::{Error, Result};
use chrono::{Local, NaiveDateTime};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

const MIN_SESSION: Duration = Duration::from_secs(5 * 60);

/// Рядок таблиці settings із таймером, який ще не завершили.
const KEY: &str = "timer";

/// Момент одразу на двох годинниках: тривалість рахуємо за `clock`, бо він стоїть,
/// поки комп'ютер спить, і не стрибає разом із системним часом.
#[derive(Debug, Clone, Copy)]
pub struct Moment {
    pub clock: Instant,
    pub date: NaiveDateTime,
}

impl Moment {
    pub fn now() -> Self {
        Self { clock: Instant::now(), date: Local::now().naive_local() }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Focus,
    Break,
}

/// Над чим працюють під час сесії.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct About {
    pub subject_id: Option<i64>,
    pub task_id: Option<i64>,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Timer {
    pub phase: Phase,
    pub semester_id: i64,
    pub about: About,
    pub planned: Duration,
    started_at: NaiveDateTime,
    /// Коли востаннє зупинили; поки таймер іде, не має значення.
    stopped_at: NaiveDateTime,
    /// Скільки набігло до останнього запуску.
    counted: Duration,
    #[serde(skip)]
    running: Option<Instant>,
}

impl Timer {
    pub fn start(phase: Phase, minutes: i64, semester_id: i64, about: About, now: Moment) -> Self {
        Self {
            phase,
            semester_id,
            about,
            planned: Duration::from_secs(minutes.max(1) as u64 * 60),
            started_at: now.date,
            stopped_at: now.date,
            counted: Duration::ZERO,
            running: Some(now.clock),
        }
    }

    pub fn running(&self) -> bool {
        self.running.is_some()
    }

    pub fn elapsed(&self, now: Moment) -> Duration {
        let current = self.running.map_or(Duration::ZERO, |since| now.clock.saturating_duration_since(since));
        (self.counted + current).min(self.planned)
    }

    pub fn finished(&self, now: Moment) -> bool {
        self.elapsed(now) >= self.planned
    }

    pub fn pause(&mut self, now: Moment) {
        if self.running() {
            self.counted = self.elapsed(now);
            self.stopped_at = now.date;
            self.running = None;
        }
    }

    pub fn resume(&mut self, now: Moment) {
        self.running.get_or_insert(now.clock);
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Session {
    pub id: i64,
    #[serde(flatten)]
    pub about: About,
    pub started_at: NaiveDateTime,
    pub ended_at: NaiveDateTime,
    /// Час роботи без пауз.
    pub seconds: i64,
}

impl Store {
    /// Незавершений таймер із минулого запуску, на паузі.
    pub fn saved_timer(&self) -> Result<Option<Timer>> {
        let saved: Option<String> = self
            .db
            .query_row("SELECT value FROM settings WHERE key = ?1", [KEY], |r| r.get(0))
            .optional()?;
        Ok(saved.map(|s| serde_json::from_str(&s)).transpose()?)
    }

    /// Запам'ятовує таймер, щоб він пережив закриття застосунку.
    pub fn save_timer(&mut self, timer: Option<&Timer>, now: Moment) -> Result<()> {
        let Some(timer) = timer else {
            self.db.execute("DELETE FROM settings WHERE key = ?1", [KEY])?;
            return Ok(());
        };
        let mut paused = timer.clone();
        paused.pause(now);
        self.db.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            params![KEY, serde_json::to_string(&paused)?],
        )?;
        Ok(())
    }

    /// Прибирає таймер і, якщо це був достатньо довгий фокус, зберігає сесію.
    /// Повертає, чи збережено.
    pub fn finish_timer(&mut self, timer: &Timer, now: Moment) -> Result<bool> {
        let worked = timer.elapsed(now);
        let keep = timer.phase == Phase::Focus && worked >= MIN_SESSION;
        let ended = if timer.running() { now.date } else { timer.stopped_at };
        let tx = self.db.transaction()?;
        tx.execute("DELETE FROM settings WHERE key = ?1", [KEY])?;
        let mut saved = false;
        if keep {
            // Поки йшов таймер, семестр, предмет чи завдання могли видалити.
            saved = tx.execute(
                "INSERT INTO focus_sessions
                     (semester_id, subject_id, task_id, note, started_at, ended_at, seconds)
                 SELECT id, (SELECT id FROM subjects WHERE id = ?2), (SELECT id FROM tasks WHERE id = ?3),
                        ?4, ?5, ?6, ?7
                 FROM semesters WHERE id = ?1",
                params![
                    timer.semester_id,
                    timer.about.subject_id,
                    timer.about.task_id,
                    timer.about.note.trim(),
                    text(timer.started_at),
                    text(ended),
                    worked.as_secs() as i64
                ],
            )? > 0;
            if let Some(subject) = timer.about.subject_id {
                touch_subject(&tx, subject)?;
            }
        }
        tx.commit()?;
        Ok(saved)
    }

    /// Сесії семестру, найновіші перші.
    pub fn sessions(&self, semester: i64) -> Result<Vec<Session>> {
        let mut query = self.db.prepare(
            "SELECT id, subject_id, task_id, note, started_at, ended_at, seconds
             FROM focus_sessions WHERE semester_id = ?1 ORDER BY started_at DESC, id DESC",
        )?;
        let rows = query.query_map([semester], |r| {
            Ok(Session {
                id: r.get(0)?,
                about: About { subject_id: r.get(1)?, task_id: r.get(2)?, note: r.get(3)? },
                started_at: moment(r, 4)?,
                ended_at: moment(r, 5)?,
                seconds: r.get(6)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn update_session(&mut self, id: i64, about: &About) -> Result<()> {
        self.check_about(about)?;
        self.db.execute(
            "UPDATE focus_sessions SET subject_id = ?2, task_id = ?3, note = ?4 WHERE id = ?1",
            params![id, about.subject_id, about.task_id, about.note.trim()],
        )?;
        Ok(())
    }

    pub fn delete_session(&mut self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM focus_sessions WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Завдання має належати вибраному предмету.
    pub fn check_about(&self, about: &About) -> Result<()> {
        let Some(task) = about.task_id else { return Ok(()) };
        let owner: Option<i64> = self
            .db
            .query_row("SELECT subject_id FROM tasks WHERE id = ?1", [task], |r| r.get(0))
            .optional()?;
        match owner {
            None => Err(Error::new("Завдання не знайдено.")),
            Some(_) if owner != about.subject_id => Err(Error::new("Це завдання належить іншому предмету.")),
            _ => Ok(()),
        }
    }

    pub fn subject_name(&self, id: i64) -> Result<Option<String>> {
        Ok(self.db.query_row("SELECT name FROM subjects WHERE id = ?1", [id], |r| r.get(0)).optional()?)
    }
}

const FORMAT: &str = "%Y-%m-%dT%H:%M:%S";

fn text(moment: NaiveDateTime) -> String {
    moment.format(FORMAT).to_string()
}

fn moment(row: &rusqlite::Row, column: usize) -> rusqlite::Result<NaiveDateTime> {
    NaiveDateTime::parse_from_str(&row.get::<_, String>(column)?, FORMAT).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(column, rusqlite::types::Type::Text, Box::new(e))
    })
}
