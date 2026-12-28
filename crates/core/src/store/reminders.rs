//! Нагадування про дедлайни: коли сповіщати й що показує дзвіник.
//!
//! Сповіщення надсилає або вікно, або фоновий процес: хто перший забрав нагадування через
//! [`Store::claim_reminders`]. Тому про одне й те саме двічі не нагадуємо.

use super::{date, study, Store};
use crate::lang::Lang;
use crate::Result;
use chrono::{Duration, NaiveDate, NaiveDateTime, NaiveTime};
use rusqlite::{params, OptionalExtension, TransactionBehavior};
use serde::Serialize;

/// Термін без часу — це кінець дня, але нагадувати опівночі незручно, тож години
/// відлічуються від шостої вечора.
const EVENING: (u32, u32) = (18, 0);
const END_OF_DAY: (u32, u32) = (23, 59);

#[derive(Debug, Clone, Serialize)]
pub struct Reminder {
    pub task_id: i64,
    pub subject_id: i64,
    pub semester_id: i64,
    pub title: String,
    pub subject: String,
    pub subject_kind: String,
    pub color: i64,
    pub due_date: NaiveDate,
    pub due_time: Option<String>,
    pub overdue: bool,
    /// Під дзвіником цього ще не бачили.
    pub unread: bool,
    #[serde(skip)]
    at: NaiveDateTime,
    #[serde(skip)]
    notified: Option<String>,
}

impl Reminder {
    /// «сьогодні, 14:00», «завтра» або «30.12».
    pub fn when(&self, today: NaiveDate) -> String {
        let day = match (self.due_date - today).num_days() {
            0 => Lang::current().pick("сьогодні", "today", "dziś").to_string(),
            1 => Lang::current().pick("завтра", "tomorrow", "jutro").to_string(),
            _ => self.due_date.format("%d.%m").to_string(),
        };
        match &self.due_time {
            Some(time) => format!("{day}, {time}"),
            None => day,
        }
    }

    /// Останнє, що сталося із завданням: минув термін або настав час нагадати.
    fn moment(&self) -> NaiveDateTime {
        if self.overdue { at(self.due_date, self.due_time.as_deref(), END_OF_DAY) } else { self.at }
    }
}

fn at(date: NaiveDate, time: Option<&str>, otherwise: (u32, u32)) -> NaiveDateTime {
    let time = time
        .and_then(|t| NaiveTime::parse_from_str(t, "%H:%M").ok())
        .or_else(|| NaiveTime::from_hms_opt(otherwise.0, otherwise.1, 0))
        .unwrap_or_default();
    date.and_time(time)
}

/// Коли нагадати про термін за стільки годин.
pub fn remind_at(date: NaiveDate, time: Option<&str>, hours: i64) -> NaiveDateTime {
    at(date, time, EVENING) - Duration::hours(hours)
}

/// Рядки такого вигляду порівнюються так само, як моменти.
pub(super) fn stamp(moment: NaiveDateTime) -> String {
    moment.format("%Y-%m-%dT%H:%M").to_string()
}

impl Store {
    /// Вміст дзвіника: невиконані завдання, про які вже час нагадати, найближчий термін перший.
    pub fn reminders(&self, now: NaiveDateTime) -> Result<Vec<Reminder>> {
        let usual = study::read(&self.db)?.remind_hours;
        let mut query = self.db.prepare(
            "SELECT t.id, t.subject_id, s.semester_id, t.title, s.name, s.kind, s.color,
                    t.due_date, t.due_time, coalesce(t.remind_hours, ?1), t.notified, t.seen, m.active
             FROM tasks t JOIN subjects s ON s.id = t.subject_id JOIN semesters m ON m.id = s.semester_id
             WHERE t.status <> 'done' AND t.due_date IS NOT NULL AND coalesce(t.remind_hours, ?1) > 0
             ORDER BY t.due_date, coalesce(t.due_time, '24:00'), t.id",
        )?;
        let mut rows = query.query([usual])?;
        let mut found = Vec::new();
        while let Some(r) = rows.next()? {
            let due_date = date(r, 7)?;
            let due_time: Option<String> = r.get(8)?;
            let overdue = at(due_date, due_time.as_deref(), END_OF_DAY) < now;
            let remind = remind_at(due_date, due_time.as_deref(), r.get(9)?);
            // Прострочене з минулих семестрів уже не актуальне.
            if remind > now || (overdue && !r.get::<_, bool>(12)?) {
                continue;
            }
            let mut reminder = Reminder {
                task_id: r.get(0)?,
                subject_id: r.get(1)?,
                semester_id: r.get(2)?,
                title: r.get(3)?,
                subject: r.get(4)?,
                subject_kind: r.get(5)?,
                color: r.get(6)?,
                due_date,
                due_time,
                overdue,
                unread: false,
                at: remind,
                notified: r.get(10)?,
            };
            let seen: Option<String> = r.get(11)?;
            reminder.unread = seen.is_none_or(|seen| seen < stamp(reminder.moment()));
            found.push(reminder);
        }
        Ok(found)
    }

    pub fn mark_reminders_seen(&mut self, now: NaiveDateTime) -> Result<()> {
        let unread: Vec<Reminder> = self.reminders(now)?.into_iter().filter(|r| r.unread).collect();
        let tx = self.db.transaction()?;
        for reminder in unread {
            tx.execute(
                "UPDATE tasks SET seen = ?2 WHERE id = ?1",
                params![reminder.task_id, stamp(reminder.moment())],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Забирає нагадування, які треба показати зараз. Повторний виклик їх уже не поверне.
    /// Якщо термін минув, поки комп'ютер був вимкнений, лишається тільки запис під дзвіником.
    pub fn claim_reminders(&mut self, now: NaiveDateTime) -> Result<Vec<Reminder>> {
        let mut due = self.reminders(now)?;
        due.retain(|r| !r.overdue && r.notified.as_ref().is_none_or(|sent| *sent < stamp(r.at)));
        if due.is_empty() {
            return Ok(due);
        }
        let tx = self.db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut claimed = Vec::new();
        for reminder in due {
            // Інший процес міг забрати його між читанням і записом.
            let won = tx.execute(
                "UPDATE tasks SET notified = ?2 WHERE id = ?1 AND notified IS ?3",
                params![reminder.task_id, stamp(reminder.at), reminder.notified],
            )?;
            if won > 0 {
                claimed.push(reminder);
            }
        }
        tx.commit()?;
        Ok(claimed)
    }

    /// Повертає нагадування, яке не вдалося показати, щоб спробувати ще раз.
    pub fn release_reminder(&mut self, reminder: &Reminder) -> Result<()> {
        self.db.execute(
            "UPDATE tasks SET notified = ?2 WHERE id = ?1 AND notified = ?3",
            params![reminder.task_id, reminder.notified, stamp(reminder.at)],
        )?;
        Ok(())
    }

    /// Семестр і предмет завдання, щоб відкрити його зі сповіщення.
    pub fn task_place(&self, task: i64) -> Result<Option<(i64, i64)>> {
        Ok(self
            .db
            .query_row(
                "SELECT s.semester_id, s.id FROM tasks t JOIN subjects s ON s.id = t.subject_id
                 WHERE t.id = ?1",
                [task],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?)
    }
}
