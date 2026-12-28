//! Перегляд і застосування імпорту: порівнює файл із тим, що вже є в базі.

use super::{insert_subject, Store, SubjectInput};
use crate::schedule::{self, Course, Lesson, Profile, Schedule, SubgroupChoice, Warning};
use crate::Result;
use chrono::{Datelike, Local, NaiveDate};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Deserialize)]
pub struct ImportRequest {
    pub path: PathBuf,
    /// `None` — взяти профіль минулого імпорту цього семестру.
    pub profile: Option<Profile>,
    /// Курси (`Course::key`), які користувач зняв із позначки: їх не чіпаємо.
    #[serde(default)]
    pub skipped: Vec<String>,
}

/// Що зміниться в календарі.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Summary {
    pub added: usize,
    pub updated: usize,
    pub removed: usize,
    pub unchanged: usize,
    /// Змінені вручну заняття, які лишаються як є.
    pub kept: usize,
}

#[derive(Debug, Serialize)]
pub struct PreviewCourse {
    #[serde(flatten)]
    pub course: Course,
    /// Плитка вже є в семестрі.
    pub exists: bool,
}

#[derive(Debug, Serialize)]
pub struct Preview {
    pub file_name: String,
    pub sheet: String,
    pub title: String,
    pub specializations: Vec<schedule::Specialization>,
    pub profile: Profile,
    pub subgroups: Vec<SubgroupChoice>,
    pub courses: Vec<PreviewCourse>,
    pub warnings: Vec<Warning>,
    pub extras: Vec<String>,
    pub first_date: Option<NaiveDate>,
    pub last_date: Option<NaiveDate>,
    /// Скільки занять поза межами семестру: ознака, що вибрано не той файл.
    pub outside_semester: usize,
    pub summary: Summary,
}

struct Stored {
    id: i64,
    key: String,
    date: NaiveDate,
    start: String,
    edited: bool,
}

struct Plan<'a> {
    add: Vec<(&'a Course, &'a Lesson)>,
    /// Наявне заняття → яким воно має стати.
    keep: Vec<(i64, &'a Course, &'a Lesson)>,
    remove: Vec<i64>,
    kept: usize,
}

fn hm(time: chrono::NaiveTime) -> String {
    time.format("%H:%M").to_string()
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

impl Store {
    pub fn preview_import(&self, semester: i64, request: &ImportRequest) -> Result<Preview> {
        let schedule = self.read_schedule(semester, request)?;
        let info = self.semester(semester)?;
        let plan = plan(&self.db, semester, &schedule.courses, &request.skipped)?;
        let summary = apply(&self.db, semester, &plan, Mode::Count)?;

        let dates = || {
            schedule
                .courses
                .iter()
                .flat_map(|c| c.lessons.iter().map(|l| l.date))
        };
        let (first_date, last_date) = (dates().min(), dates().max());
        let outside_semester = dates()
            .filter(|d| *d < info.start_date || *d > info.end_date)
            .count();
        let mut courses = Vec::new();
        for course in schedule.courses {
            courses.push(PreviewCourse {
                exists: subject_id(&self.db, semester, &course.key)?.is_some(),
                course,
            });
        }
        Ok(Preview {
            file_name: file_name(&request.path),
            sheet: schedule.sheet,
            title: schedule.title,
            specializations: schedule.specializations,
            profile: schedule.profile,
            subgroups: schedule.subgroups,
            courses,
            warnings: schedule.warnings,
            extras: schedule.extras,
            first_date,
            last_date,
            outside_semester,
            summary,
        })
    }

    /// Застосовує імпорт цілком або, якщо сталася помилка, не змінює нічого.
    pub fn apply_import(
        &mut self,
        semester: i64,
        request: &ImportRequest,
        create_subjects: bool,
    ) -> Result<Summary> {
        let schedule = self.read_schedule(semester, request)?;
        let tx = self.db.transaction()?;
        if create_subjects {
            for course in &schedule.courses {
                if request.skipped.contains(&course.key)
                    || subject_id(&tx, semester, &course.key)?.is_some()
                {
                    continue;
                }
                insert_subject(
                    &tx,
                    semester,
                    &SubjectInput {
                        name: course.name.clone(),
                        kind: course.kind.id().to_string(),
                        teacher: course.teacher.clone(),
                        color: None,
                        url: String::new(),
                        meeting_url: String::new(),
                        pinned: false,
                    },
                )?;
            }
        }
        let plan = plan(&tx, semester, &schedule.courses, &request.skipped)?;
        let summary = apply(&tx, semester, &plan, Mode::Write)?;
        let profile = serde_json::to_string(&schedule.profile)?;
        tx.execute(
            "UPDATE semesters SET import_profile = ?2 WHERE id = ?1",
            params![semester, profile],
        )?;
        tx.execute(
            "INSERT INTO imports (semester_id, file_name, imported_at, profile, event_count)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                semester,
                file_name(&request.path),
                Local::now().date_naive().to_string(),
                profile,
                (plan.add.len() + plan.keep.len() + plan.kept) as i64
            ],
        )?;
        tx.commit()?;
        Ok(summary)
    }

    fn read_schedule(&self, semester: i64, request: &ImportRequest) -> Result<Schedule> {
        let start = self.semester(semester)?.start_date;
        let first_year = if start.month() >= 8 { start.year() } else { start.year() - 1 };
        let saved = || -> Result<Option<Profile>> {
            let json: Option<String> = self.db.query_row(
                "SELECT import_profile FROM semesters WHERE id = ?1",
                [semester],
                |r| r.get(0),
            )?;
            Ok(json.map(|j| serde_json::from_str(&j)).transpose()?)
        };
        let profile = match &request.profile {
            Some(profile) => Some(profile.clone()),
            None => saved()?,
        };
        schedule::read(&request.path, profile.as_ref(), first_year)
    }
}

fn subject_id(db: &Connection, semester: i64, key: &str) -> Result<Option<i64>> {
    Ok(db
        .query_row(
            "SELECT id FROM subjects WHERE semester_id = ?1 AND import_key = ?2",
            params![semester, key],
            |r| r.get(0),
        )
        .optional()?)
}

/// Зіставляє заняття з файлу з раніше імпортованими за ключем
/// «курс + дата + початок». Створені вручну події сюди не потрапляють.
fn plan<'a>(
    db: &Connection,
    semester: i64,
    courses: &'a [Course],
    skipped: &[String],
) -> Result<Plan<'a>> {
    let mut query = db.prepare(
        "SELECT id, import_key, import_date, import_start, edited FROM events
         WHERE semester_id = ?1 AND source = 'import' ORDER BY id",
    )?;
    let mut stored: Vec<Stored> = query
        .query_map([semester], |r| {
            Ok(Stored {
                id: r.get(0)?,
                key: r.get(1)?,
                date: super::date(r, 2)?,
                start: r.get(3)?,
                edited: r.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    stored.retain(|s| !skipped.contains(&s.key));

    let mut plan = Plan { add: Vec::new(), keep: Vec::new(), remove: Vec::new(), kept: 0 };
    let mut exact: HashMap<(String, NaiveDate, String), Stored> = stored
        .into_iter()
        .map(|s| ((s.key.clone(), s.date, s.start.clone()), s))
        .collect();
    let place = |plan: &mut Plan<'a>, old: Stored, course: &'a Course, lesson: &'a Lesson| {
        if old.edited {
            plan.kept += 1;
        } else {
            plan.keep.push((old.id, course, lesson));
        }
    };

    let mut unmatched = Vec::new();
    for course in courses.iter().filter(|c| !skipped.contains(&c.key)) {
        for lesson in &course.lessons {
            match exact.remove(&(course.key.clone(), lesson.date, hm(lesson.start))) {
                Some(old) => place(&mut plan, old, course, lesson),
                None => unmatched.push((course, lesson)),
            }
        }
    }
    // Того самого дня змінився початок: це те саме заняття, а не нове.
    for (course, lesson) in unmatched {
        let moved = exact
            .keys()
            .filter(|(key, date, _)| *key == course.key && *date == lesson.date)
            .min()
            .cloned();
        match moved.and_then(|key| exact.remove(&key)) {
            Some(old) => place(&mut plan, old, course, lesson),
            None => plan.add.push((course, lesson)),
        }
    }
    for old in exact.into_values() {
        if old.edited {
            plan.kept += 1;
        } else {
            plan.remove.push(old.id);
        }
    }
    Ok(plan)
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    /// Лише порахувати зміни для попереднього перегляду.
    Count,
    Write,
}

fn apply(db: &Connection, semester: i64, plan: &Plan, mode: Mode) -> Result<Summary> {
    let mut summary = Summary {
        added: plan.add.len(),
        removed: plan.remove.len(),
        kept: plan.kept,
        ..Default::default()
    };
    for (id, course, lesson) in &plan.keep {
        let same = db.query_row(
            "SELECT title = ?2 AND start_time = ?3 AND end_time = ?4 AND room = ?5
                    AND online = ?6 AND teacher = ?7 AND usual_time IS ?8
                    AND shared_with = ?9 AND note = ?10
             FROM events WHERE id = ?1",
            params![
                id,
                course.name,
                hm(lesson.start),
                hm(lesson.end),
                lesson.room.as_deref().unwrap_or(""),
                lesson.online,
                lesson.teacher,
                lesson.usual_time,
                serde_json::to_string(&lesson.shared_with)?,
                course.notes.join("\n"),
            ],
            |r| r.get::<_, bool>(0),
        )?;
        if same {
            summary.unchanged += 1;
        } else {
            summary.updated += 1;
        }
    }
    if mode == Mode::Count {
        return Ok(summary);
    }

    for id in &plan.remove {
        db.execute("DELETE FROM events WHERE id = ?1", [id])?;
    }
    for (id, course, lesson) in &plan.keep {
        db.execute("DELETE FROM events WHERE id = ?1", [id])?;
        insert_lesson(db, semester, Some(*id), course, lesson)?;
    }
    for (course, lesson) in &plan.add {
        insert_lesson(db, semester, None, course, lesson)?;
    }
    Ok(summary)
}

fn insert_lesson(
    db: &Connection,
    semester: i64,
    id: Option<i64>,
    course: &Course,
    lesson: &Lesson,
) -> Result<()> {
    db.execute(
        "INSERT INTO events (id, semester_id, subject_id, title, kind, date, start_time, end_time,
                             room, online, teacher, note, usual_time, shared_with, source,
                             import_key, import_date, import_start)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, 'import',
                 ?15, ?6, ?7)",
        params![
            id,
            semester,
            subject_id(db, semester, &course.key)?,
            course.name,
            course.kind.id(),
            lesson.date.to_string(),
            hm(lesson.start),
            hm(lesson.end),
            lesson.room.as_deref().unwrap_or(""),
            lesson.online,
            lesson.teacher,
            course.notes.join("\n"),
            lesson.usual_time,
            serde_json::to_string(&lesson.shared_with)?,
            course.key,
        ],
    )?;
    Ok(())
}
