//! Кімнати онлайн-занять, прочитані з платформи. Правила вибору — у `crate::moodle::rooms`.

use super::{Event, Store};
use crate::moodle::rooms::{choose, rooms, Lesson, Room};
use crate::moodle::Course;
use crate::Result;
use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RoomLink {
    /// Порожньо для посилання, яке користувач додав до предмета сам.
    pub name: String,
    pub url: String,
    /// Кімната саме для цього дня, а не стала.
    pub dated: bool,
    #[serde(skip)]
    pub module: Option<i64>,
}

impl RoomLink {
    fn new(room: &Room) -> Self {
        Self { name: room.name.clone(), url: room.url.clone(), dated: room.date.is_some(), module: room.module }
    }
}

const TIME: &str = "%H:%M";

impl Store {
    /// Замінює кімнати предмета прочитаними з курсу.
    pub fn save_rooms(&mut self, subject: i64, course: &Course) -> Result<()> {
        let found = rooms(course, &self.moodle_local(subject)?);
        let tx = self.db.transaction()?;
        tx.execute("DELETE FROM rooms WHERE subject_id = ?1", [subject])?;
        for room in found {
            tx.execute(
                "INSERT INTO rooms (subject_id, module, name, url, date, time) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    subject,
                    room.module,
                    room.name,
                    room.url,
                    room.date.map(|d| d.to_string()),
                    room.time.map(|t| t.format(TIME).to_string())
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Курс платформи, з яким звіряється предмет події.
    pub fn event_course(&self, event: i64) -> Result<Option<(i64, i64)>> {
        Ok(self
            .db
            .query_row(
                "SELECT m.subject_id, m.course_id FROM events e JOIN moodle_courses m ON m.subject_id = e.subject_id
                 WHERE e.id = ?1 AND m.course_id IS NOT NULL",
                [event],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?)
    }

    /// Кімнати однієї події, найімовірніша перша.
    pub fn event_rooms(&self, event: i64, now: NaiveDateTime) -> Result<Vec<RoomLink>> {
        let place: Option<(i64, NaiveDate)> = self
            .db
            .query_row("SELECT semester_id, date FROM events WHERE id = ?1", [event], |r| Ok((r.get(0)?, super::date(r, 1)?)))
            .optional()?;
        let Some((semester, date)) = place else { return Ok(Vec::new()) };
        let events = self.events_at(semester, date, date, now)?;
        Ok(events.into_iter().find(|e| e.id == event).map(|e| e.rooms).unwrap_or_default())
    }

    /// Посилання користувача важливіше за сталу кімнату платформи, але не за кімнату саме цього дня.
    pub(super) fn fill_rooms(&self, semester: i64, events: &mut [Event], now: NaiveDateTime) -> Result<()> {
        let mut query = self.db.prepare(
            "SELECT r.subject_id, r.module, r.name, r.url, r.date, r.time
             FROM rooms r JOIN subjects s ON s.id = r.subject_id WHERE s.semester_id = ?1 ORDER BY r.id",
        )?;
        let mut rooms: HashMap<i64, Vec<Room>> = HashMap::new();
        let mut rows = query.query([semester])?;
        while let Some(r) = rows.next()? {
            let time: Option<String> = r.get(5)?;
            let date: Option<String> = r.get(4)?;
            rooms.entry(r.get(0)?).or_default().push(Room {
                module: r.get(1)?,
                name: r.get(2)?,
                url: r.get(3)?,
                date: date.and_then(|d| d.parse().ok()),
                time: time.and_then(|t| NaiveTime::parse_from_str(&t, TIME).ok()),
            });
        }
        let mut query =
            self.db.prepare("SELECT id, meeting_url FROM subjects WHERE semester_id = ?1 AND meeting_url != ''")?;
        let own: HashMap<i64, String> =
            query.query_map([semester], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;

        let mut days: HashMap<(i64, NaiveDate), Vec<i64>> = HashMap::new();
        for event in events.iter() {
            if let Some(subject) = event.subject_id {
                days.entry((subject, event.date)).or_default().push(event.id);
            }
        }
        for event in events.iter_mut() {
            let Some(subject) = event.subject_id else { continue };
            let same_day = &days[&(subject, event.date)];
            let clock = |time: &str| NaiveTime::parse_from_str(time, TIME).unwrap_or_default();
            let lesson = Lesson {
                date: event.date,
                start: clock(&event.start),
                end: clock(&event.end),
                place: (same_day.iter().position(|id| *id == event.id).unwrap_or(0), same_day.len()),
            };
            let found = rooms.get(&subject).map(|rooms| choose(rooms, &lesson, now)).unwrap_or_default();
            // Аудиторне заняття буває водночас і онлайн, але тоді кімнату створюють саме на цей день.
            event.rooms = found.into_iter().map(RoomLink::new).filter(|r| r.dated || event.online).collect();
            if let Some(url) = own.get(&subject).filter(|_| event.online) {
                let at = event.rooms.iter().take_while(|r| r.dated).count();
                event.rooms.insert(at, RoomLink { name: String::new(), url: url.clone(), dated: false, module: None });
            }
        }
        Ok(())
    }
}
