//! Налаштування навчання. Вони лежать у базі, а не у вікні застосунку, бо потрібні
//! й фоновим нагадуванням, і для середнього бала.

use super::tasks::MAX_REMIND_HOURS;
use super::Store;
use crate::{Error, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

const KEY: &str = "study";

/// Оцінки, для яких задають межу у відсотках. Нижче першої межі — 2.
const MARKS: [f64; 5] = [3.0, 3.5, 4.0, 4.5, 5.0];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Study {
    /// За скільки годин до терміну нагадувати, якщо в завданні не вказано інше. 0 — ніколи.
    pub remind_hours: i64,
    /// Від скількох відсотків ставиться 3; 3,5; 4; 4,5; 5.
    pub scale: [f64; 5],
    pub focus_minutes: i64,
    pub break_minutes: i64,
    /// Скільки сесій фокусу хочеться зробити за день.
    pub focus_goal: i64,
}

impl Default for Study {
    fn default() -> Self {
        Self {
            remind_hours: 24,
            scale: [50.0, 60.0, 70.0, 80.0, 90.0],
            focus_minutes: 50,
            break_minutes: 10,
            focus_goal: 4,
        }
    }
}

impl Study {
    /// Переводить відсотки у шкалу 2–5.
    pub fn mark(&self, percent: f64) -> f64 {
        let reached = self.scale.iter().take_while(|limit| percent >= **limit).count();
        if reached == 0 { 2.0 } else { MARKS[reached - 1] }
    }
}

pub(super) fn read(db: &Connection) -> Result<Study> {
    let saved: Option<String> = db
        .query_row("SELECT value FROM settings WHERE key = ?1", [KEY], |r| r.get(0))
        .optional()?;
    Ok(saved.map(|s| serde_json::from_str(&s)).transpose()?.unwrap_or_default())
}

impl Store {
    pub fn study(&self) -> Result<Study> {
        read(&self.db)
    }

    pub fn save_study(&mut self, study: &Study) -> Result<()> {
        if !(0..=MAX_REMIND_HOURS).contains(&study.remind_hours) {
            return Err(Error::new("Нагадування можна поставити не раніше ніж за рік."));
        }
        let inside = study.scale.iter().all(|limit| (1.0..=100.0).contains(limit));
        if !inside || study.scale.windows(2).any(|pair| pair[0] >= pair[1]) {
            return Err(Error::new(
                "Межі мають бути від 1 до 100 %, і кожна наступна оцінка — від більшого відсотка.",
            ));
        }
        if !(5..=180).contains(&study.focus_minutes)
            || !(1..=60).contains(&study.break_minutes)
            || !(1..=20).contains(&study.focus_goal)
        {
            return Err(Error::new("Фокус має тривати від 5 до 180 хвилин, перерва — від 1 до 60."));
        }
        self.db.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            params![KEY, serde_json::to_string(study)?],
        )?;
        Ok(())
    }
}
