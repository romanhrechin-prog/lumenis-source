//! Скільки зроблено кожного дня: для графіка активності на Головній.

use super::topics::today;
use super::{date, Store};
use crate::Result;
use chrono::NaiveDate;
use rusqlite::params;
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ActiveDay {
    pub date: NaiveDate,
    pub sessions: i64,
    /// Час у фокусі.
    pub seconds: i64,
    /// Виконані завдання.
    pub tasks: i64,
    /// Сторінки тем і нотатки, у яких щось написано.
    pub pages: i64,
    /// Файли з виконаною роботою.
    pub works: i64,
}

impl Store {
    /// Дні, коли щось робилося, у всіх семестрах. Перенесене з платформи саме собою активністю
    /// не є, а от здана там робота — є, і рахується днем здачі.
    pub fn activity(&self, from: NaiveDate, to: NaiveDate) -> Result<Vec<ActiveDay>> {
        let mut query = self.db.prepare(
            "SELECT day, sum(sessions), sum(seconds), sum(tasks), sum(pages), sum(works) FROM (
                 SELECT substr(started_at, 1, 10) AS day, 1 AS sessions, seconds, 0 AS tasks, 0 AS pages, 0 AS works
                 FROM focus_sessions
                 UNION ALL SELECT completed_on, 0, 0, 1, 0, 0 FROM tasks WHERE status = 'done' AND completed_on IS NOT NULL
                 UNION ALL SELECT date, 0, 0, 0, 1, 0 FROM writing
                 UNION ALL SELECT added_on, 0, 0, 0, 0, 1 FROM topic_files WHERE role = 'work'
             ) WHERE day BETWEEN ?1 AND ?2 GROUP BY day ORDER BY day",
        )?;
        let rows = query.query_map(params![from.to_string(), to.to_string()], |r| {
            Ok(ActiveDay {
                date: date(r, 0)?,
                sessions: r.get(1)?,
                seconds: r.get(2)?,
                tasks: r.get(3)?,
                pages: r.get(4)?,
                works: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Запам'ятовує, що сьогодні писали цю сторінку.
    pub(super) fn wrote(&self, kind: &str, id: i64) -> Result<()> {
        self.db.execute(
            "INSERT OR IGNORE INTO writing (date, page) VALUES (?1, ?2)",
            params![today(), format!("{kind} {id}")],
        )?;
        Ok(())
    }
}
