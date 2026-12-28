//! Оцінки: у шкалі 2–5, у відсотках або просто «Pozytywna» чи «Negatywna».
//! Середній бал завжди у шкалі 2–5, оцінки без числа в нього не входять.

use super::topics::touch_subject;
use super::{date, required, Store};
use crate::{Error, Result};
use chrono::NaiveDate;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Unit {
    /// Шкала 2–5.
    Scale,
    Percent,
    /// Без числа: 1 — «Pozytywna», 0 — «Negatywna».
    Pass,
}

impl Unit {
    pub(crate) fn id(self) -> &'static str {
        match self {
            Unit::Scale => "scale",
            Unit::Percent => "percent",
            Unit::Pass => "pass",
        }
    }

    pub(super) fn from_id(id: &str) -> Self {
        match id {
            "percent" => Unit::Percent,
            "pass" => Unit::Pass,
            _ => Unit::Scale,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Grade {
    pub id: i64,
    pub subject_id: i64,
    pub task_id: Option<i64>,
    pub title: String,
    pub unit: Unit,
    pub value: f64,
    /// Те саме у шкалі 2–5, за таблицею з Налаштувань. `None` — оцінка без числа.
    pub mark: Option<f64>,
    pub date: NaiveDate,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GradeInput {
    pub task_id: Option<i64>,
    pub title: String,
    pub unit: Unit,
    pub value: f64,
    pub date: NaiveDate,
}

impl Store {
    /// Оцінки семестру, найновіші перші.
    pub fn grades(&self, semester: i64) -> Result<Vec<Grade>> {
        let study = self.study()?;
        let mut query = self.db.prepare(
            "SELECT g.id, g.subject_id, g.task_id, g.title, g.unit, g.value, g.date
             FROM grades g JOIN subjects s ON s.id = g.subject_id
             WHERE s.semester_id = ?1 ORDER BY g.date DESC, g.id DESC",
        )?;
        let rows = query.query_map([semester], |r| {
            let unit = Unit::from_id(&r.get::<_, String>(4)?);
            let value = r.get(5)?;
            Ok(Grade {
                id: r.get(0)?,
                subject_id: r.get(1)?,
                task_id: r.get(2)?,
                title: r.get(3)?,
                unit,
                value,
                mark: match unit {
                    Unit::Scale => Some(value),
                    Unit::Percent => Some(study.mark(value)),
                    Unit::Pass => None,
                },
                date: date(r, 6)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Середній бал кожного предмета, де є хоч одна оцінка з числом.
    pub(super) fn averages(&self, semester: i64) -> Result<HashMap<i64, f64>> {
        let mut marks: HashMap<i64, Vec<f64>> = HashMap::new();
        for grade in self.grades(semester)? {
            if let Some(mark) = grade.mark {
                marks.entry(grade.subject_id).or_default().push(mark);
            }
        }
        Ok(marks
            .into_iter()
            .map(|(subject, marks)| (subject, marks.iter().sum::<f64>() / marks.len() as f64))
            .collect())
    }

    pub fn create_grade(&mut self, subject: i64, input: &GradeInput) -> Result<i64> {
        let title = check(&self.db, subject, None, input)?;
        self.db.execute(
            "INSERT INTO grades (subject_id, task_id, title, unit, value, date)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![subject, input.task_id, title, input.unit.id(), input.value, input.date.to_string()],
        )?;
        let id = self.db.last_insert_rowid();
        touch_subject(&self.db, subject)?;
        Ok(id)
    }

    pub fn update_grade(&mut self, id: i64, input: &GradeInput) -> Result<()> {
        let subject = self.grade_subject(id)?;
        let title = check(&self.db, subject, Some(id), input)?;
        self.db.execute(
            "UPDATE grades SET task_id = ?2, title = ?3, unit = ?4, value = ?5, date = ?6 WHERE id = ?1",
            params![id, input.task_id, title, input.unit.id(), input.value, input.date.to_string()],
        )?;
        touch_subject(&self.db, subject)
    }

    /// Викладач змінив оцінку: назва, дата й завдання лишаються.
    pub(super) fn set_mark(&mut self, id: i64, unit: Unit, value: f64) -> Result<()> {
        let subject = self.grade_subject(id)?;
        self.db.execute("UPDATE grades SET unit = ?2, value = ?3 WHERE id = ?1", params![id, unit.id(), value])?;
        touch_subject(&self.db, subject)
    }

    pub fn delete_grade(&mut self, id: i64) -> Result<()> {
        let subject = self.grade_subject(id)?;
        self.db.execute("DELETE FROM grades WHERE id = ?1", [id])?;
        touch_subject(&self.db, subject)
    }

    fn grade_subject(&self, id: i64) -> Result<i64> {
        self.db
            .query_row("SELECT subject_id FROM grades WHERE id = ?1", [id], |r| r.get(0))
            .optional()?
            .ok_or_else(|| Error::new("Оцінку не знайдено."))
    }
}

fn check(db: &Connection, subject: i64, grade: Option<i64>, input: &GradeInput) -> Result<String> {
    let title = required(&input.title, "Робота")?;
    match input.unit {
        Unit::Scale if !(2.0..=5.0).contains(&input.value) => {
            return Err(Error::new("Оцінка має бути від 2 до 5."));
        }
        Unit::Percent if !(0.0..=100.0).contains(&input.value) => {
            return Err(Error::new("Відсотки мають бути від 0 до 100."));
        }
        Unit::Pass if input.value != 0.0 && input.value != 1.0 => {
            return Err(Error::new("Оцінка без числа буває лише позитивною або негативною."));
        }
        _ => {}
    }
    if let Some(task) = input.task_id {
        let (owner, graded): (i64, Option<i64>) = db
            .query_row(
                "SELECT t.subject_id, g.id FROM tasks t LEFT JOIN grades g ON g.task_id = t.id
                 WHERE t.id = ?1",
                [task],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or_else(|| Error::new("Завдання не знайдено."))?;
        if owner != subject {
            return Err(Error::new("Це завдання належить іншому предмету."));
        }
        if graded.is_some() && graded != grade {
            return Err(Error::new("Це завдання вже має оцінку. Зміни її або додай оцінку без завдання."));
        }
    }
    Ok(title)
}
