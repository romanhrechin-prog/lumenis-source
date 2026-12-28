//! Зв'язок предметів із курсами платформи й запис прийнятих змін.
//! Самі правила — у `crate::moodle::plan`.

use super::grades::{GradeInput, Unit};
use super::tasks::{Status, TaskInput};
use super::topics::{Role, TopicInput};
use super::{ImportRequest, Store, Summary};
use crate::moodle::marks::Mark;
use crate::moodle::plan::{self, Action, Change, ChangeKind, Known, LocalFile, LocalGrade, LocalTask, LocalTopic, Place, Plan};
use crate::moodle::sync::{Ask, Fetched, NewSchedule, ScheduleChoice, Snapshot};
use crate::moodle::{guess_course, Account, Course, CourseInfo, RemoteFile};
use crate::Result;
use chrono::{Local, NaiveDate, NaiveDateTime};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

const KEY: &str = "moodle";

/// Підключення до платформи. Ключ доступу тут не зберігається: він у системному сховищі паролів.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Moodle {
    pub site: String,
    pub account: Account,
    /// Звіряти самостійно, поки Lumenis відкрито.
    pub auto: bool,
    /// Перший список змін користувач уже переглянув.
    #[serde(default)]
    pub confirmed: bool,
    #[serde(default)]
    pub checked: Option<NaiveDateTime>,
    /// Платформа попросила ввійти знову.
    #[serde(default)]
    pub signed_out: bool,
    /// Семестр → файл розкладу на платформі.
    #[serde(default)]
    pub schedules: BTreeMap<i64, ScheduleFile>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleFile {
    pub course: i64,
    pub name: String,
    /// Яку версію файлу вже перенесено в календар.
    pub changed: i64,
}

/// Предмет і курс, з яким він звіряється.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Link {
    pub subject_id: i64,
    pub course_id: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct SyncReport {
    pub topics: usize,
    pub tasks: usize,
    pub files: usize,
    /// Оновлені терміни.
    pub due: usize,
    /// Завдання, позначені виконаними.
    pub done: usize,
    /// Нові й змінені оцінки.
    pub grades: usize,
    pub schedule: Option<Summary>,
    /// Файли, які не вдалося завантажити: спробуємо наступного разу.
    pub failed: Vec<String>,
}

/// Що робити зі зміною.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Decision {
    Accept,
    /// Не питати про це знову.
    Decline,
    /// Запропонувати наступного разу.
    Later,
}

/// Зміна в предметі.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ChangeId {
    pub subject: i64,
    pub key: String,
}

/// Які зміни записати.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Choice {
    /// Без питання: лише ті, які радимо. Решта чекає на користувача.
    Suggested,
    /// Вибір користувача. Показані, але не вибрані зміни більше не пропонуємо.
    Picked { offered: HashSet<ChangeId>, accepted: HashSet<ChangeId>, schedule: bool },
}

impl Choice {
    fn decide(&self, subject: i64, change: &Change) -> Decision {
        match self {
            Choice::Suggested if change.suggested => Decision::Accept,
            Choice::Suggested => Decision::Later,
            Choice::Picked { offered, accepted, .. } => {
                let id = ChangeId { subject, key: change.key.clone() };
                if accepted.contains(&id) {
                    Decision::Accept
                } else if offered.contains(&id) {
                    Decision::Decline
                } else {
                    Decision::Later
                }
            }
        }
    }
}

/// Зміна так, як її бачить користувач.
#[derive(Debug, Serialize)]
pub struct ChangeView {
    pub key: String,
    pub kind: ChangeKind,
    /// Назва теми, завдання або файлу.
    pub title: String,
    /// Тема або завдання, до яких це належить.
    pub place: String,
    /// Номер нової теми.
    pub number: Option<i64>,
    /// День нової теми або здачі роботи.
    pub date: Option<NaiveDate>,
    pub due: Option<NaiveDateTime>,
    pub grade: Option<Mark>,
    pub files: Vec<String>,
    /// Зміна, без якої ця не має сенсу: нова тема.
    pub parent: Option<String>,
    pub suggested: bool,
}

#[derive(Debug, Serialize)]
pub struct SubjectChanges {
    pub subject_id: i64,
    pub course_id: Option<i64>,
    pub changes: Vec<ChangeView>,
    /// Файли, для яких не видно, до якого заняття вони належать.
    pub unplaced: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct ScheduleChange {
    pub file_name: String,
    pub summary: Summary,
    /// Зникає забагато занять: таке без питання не переносимо.
    pub risky: bool,
    /// Чому файл не вдалося прочитати.
    pub error: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Overview {
    pub courses: Vec<CourseInfo>,
    pub subjects: Vec<SubjectChanges>,
    pub schedule: Option<ScheduleChange>,
    /// Файли, з яких вибрати свій розклад, якщо він ще невідомий.
    pub schedules: Vec<ScheduleChoice>,
    /// Від скількох пропозицій раніше відмовилися.
    pub declined: usize,
}

impl Overview {
    /// Скільки змін чекає на рішення.
    pub fn waiting(&self) -> usize {
        self.subjects.iter().map(|s| s.changes.len()).sum::<usize>() + usize::from(self.schedule.is_some())
    }
}

impl Store {
    pub fn moodle(&self) -> Result<Option<Moodle>> {
        let saved: Option<String> = self
            .db
            .query_row("SELECT value FROM settings WHERE key = ?1", [KEY], |r| r.get(0))
            .optional()?;
        Ok(saved.map(|s| serde_json::from_str(&s)).transpose()?)
    }

    /// `None` — відключити. Зв'язки з курсами лишаються, щоб після повторного входу не було дублів.
    pub fn save_moodle(&mut self, moodle: Option<&Moodle>) -> Result<()> {
        match moodle {
            Some(moodle) => self.db.execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                params![KEY, serde_json::to_string(moodle)?],
            )?,
            None => self.db.execute("DELETE FROM settings WHERE key = ?1", [KEY])?,
        };
        Ok(())
    }

    /// Курс кожного предмета: вибраний раніше, з посилання на сторінку предмета або схожий за назвою.
    pub fn moodle_links(&self, semester: i64, courses: &[CourseInfo]) -> Result<Vec<Link>> {
        let mut query = self.db.prepare(
            "SELECT s.id, s.name, s.kind, s.url, m.subject_id IS NOT NULL, m.course_id
             FROM subjects s LEFT JOIN moodle_courses m ON m.subject_id = s.id
             WHERE s.semester_id = ?1",
        )?;
        let mut rows = query.query([semester])?;
        let mut links = Vec::new();
        while let Some(r) = rows.next()? {
            let (name, kind, url): (String, String, String) = (r.get(1)?, r.get(2)?, r.get(3)?);
            let known = |id: &i64| courses.iter().any(|c| c.id == *id);
            let course_id = if r.get(4)? {
                r.get::<_, Option<i64>>(5)?.filter(known)
            } else {
                url.split_once("/course/view.php?id=")
                    .and_then(|(_, id)| id.split(['&', '#']).next()?.parse().ok())
                    .filter(known)
                    .or_else(|| guess_course(&name, &kind, courses))
            };
            links.push(Link { subject_id: r.get(0)?, course_id });
        }
        Ok(links)
    }

    /// Вибір користувача: з яким курсом звіряти предмет, `None` — ні з яким.
    pub fn link_course(&mut self, subject: i64, course: Option<i64>) -> Result<()> {
        // Кімнати попереднього курсу до цього предмета вже не належать.
        self.db.execute(
            "DELETE FROM rooms WHERE subject_id = ?1 AND EXISTS
             (SELECT 1 FROM moodle_courses WHERE subject_id = ?1 AND course_id IS NOT ?2)",
            params![subject, course],
        )?;
        self.db.execute(
            "INSERT INTO moodle_courses (subject_id, course_id) VALUES (?1, ?2)
             ON CONFLICT (subject_id) DO UPDATE SET course_id = excluded.course_id",
            params![subject, course],
        )?;
        Ok(())
    }

    /// Завдання платформи, про здачу яких уже відомо.
    fn moodle_sent(&self, semester: i64) -> Result<HashSet<i64>> {
        let mut query = self.db.prepare(
            "SELECT key FROM moodle_items WHERE key LIKE 'sent:assign:%'
             AND subject_id IN (SELECT id FROM subjects WHERE semester_id = ?1)",
        )?;
        let keys = query.query_map([semester], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(keys.iter().filter_map(|k| k.rsplit(':').next()?.parse().ok()).collect())
    }

    /// Що прочитати з платформи. `search` — шукати розклад і там, де його ще не бачили.
    pub fn moodle_ask(&self, semester: i64, courses: &[CourseInfo], search: bool) -> Result<Ask> {
        let linked: Vec<i64> = self.moodle_links(semester, courses)?.iter().filter_map(|l| l.course_id).collect();
        let moodle = self.moodle()?;
        let user = moodle.as_ref().map_or(0, |m| m.account.user_id);
        let schedule = moodle.and_then(|m| m.schedules.get(&semester).cloned());
        let schedule_name = self.last_schedule(semester)?;
        let search = search || schedule.is_none() && schedule_name.is_some();
        Ok(Ask {
            semester,
            user,
            sent: self.moodle_sent(semester)?,
            schedule,
            schedule_name,
            search: courses.iter().map(|c| c.id).filter(|id| search && !linked.contains(id)).collect(),
            courses: linked,
        })
    }

    pub fn moodle_overview(&self, snapshot: &Snapshot, now: NaiveDateTime) -> Result<Overview> {
        let mut subjects = Vec::new();
        let mut declined = 0;
        for link in self.moodle_links(snapshot.semester, &snapshot.courses)? {
            let mut found = SubjectChanges {
                subject_id: link.subject_id,
                course_id: link.course_id,
                changes: Vec::new(),
                unplaced: Vec::new(),
            };
            if let Some(course) = link.course_id.and_then(|id| snapshot.loaded.get(&id)) {
                let local = self.moodle_local(link.subject_id)?;
                declined += local.known.values().filter(|k| k.declined()).count();
                let plan = compare(course, local.clone(), snapshot.declined, now);
                found.changes = plan.changes.iter().map(|c| view(c, &plan, &local)).collect();
                found.unplaced = plan.unplaced;
            }
            subjects.push(found);
        }
        let schedule = match &snapshot.schedule {
            Some(new) => self.schedule_change(snapshot.semester, new)?,
            None => None,
        };
        let schedules = if snapshot.schedule_known { Vec::new() } else { snapshot.schedules.clone() };
        Ok(Overview { courses: snapshot.courses.clone(), subjects, schedule, schedules, declined })
    }

    /// Запит на імпорт розкладу, який не чіпає предметів без плитки: від них користувач колись відмовився.
    fn schedule_request(&self, semester: i64, path: &std::path::Path) -> Result<(ImportRequest, ScheduleChange)> {
        let mut request = ImportRequest { path: path.into(), profile: None, skipped: Vec::new() };
        let preview = self.preview_import(semester, &request)?;
        request.skipped = preview.courses.iter().filter(|c| !c.exists).map(|c| c.course.key.clone()).collect();
        let preview = self.preview_import(semester, &request)?;
        let summary = preview.summary;
        let before = summary.removed + summary.updated + summary.unchanged;
        let risky = summary.removed * 4 > before;
        Ok((request, ScheduleChange { file_name: preview.file_name, summary, risky, error: None }))
    }

    fn schedule_change(&self, semester: i64, new: &NewSchedule) -> Result<Option<ScheduleChange>> {
        // Без першого імпорту невідомі спеціалізація й підгрупа.
        if self.last_schedule(semester)?.is_none() {
            return Ok(None);
        }
        Ok(match self.schedule_request(semester, &new.path) {
            Ok((_, change)) => Some(change).filter(|c| !still(&c.summary)),
            // Незвичний файл не повинен заважати синхронізувати решту.
            Err(e) => Some(ScheduleChange {
                file_name: new.file.name.clone(),
                summary: Summary::default(),
                risky: true,
                error: Some(e.to_string()),
            }),
        })
    }

    /// Файли, без яких вибрані зміни не записати.
    pub fn moodle_files(&self, snapshot: &Snapshot, choice: &Choice, now: NaiveDateTime) -> Result<Vec<RemoteFile>> {
        let mut files = Vec::new();
        for (subject, course) in self.moodle_pairs(snapshot)? {
            let plan = compare(course, self.moodle_local(subject)?, snapshot.declined, now);
            for change in plan.changes.iter().filter(|c| choice.decide(subject, c) == Decision::Accept) {
                files.extend_from_slice(change.action.files());
            }
        }
        Ok(files)
    }

    /// Записує вибране. Порівняння робиться ще раз, бо за час завантаження дані могли змінитися.
    pub fn moodle_write(
        &mut self,
        snapshot: &Snapshot,
        choice: &Choice,
        fetched: Fetched,
        now: NaiveDateTime,
    ) -> Result<SyncReport> {
        let mut report = SyncReport { failed: fetched.failed, ..Default::default() };
        for (subject, course) in self.moodle_pairs(snapshot)? {
            let plan = compare(course, self.moodle_local(subject)?, snapshot.declined, now);
            self.moodle_apply(subject, plan, choice, &fetched.paths, &mut report)?;
            // Після тем: день кімнати часом видно лише з теми.
            self.save_rooms(subject, course)?;
        }
        if let Some(new) = &snapshot.schedule {
            self.write_schedule(snapshot.semester, new, choice, &mut report)?;
        }
        let links = self.moodle_links(snapshot.semester, &snapshot.courses)?;
        if let Some(mut moodle) = self.moodle()? {
            for link in links.iter().filter(|l| l.course_id.is_some()) {
                self.confirm_course(&moodle.site, link)?;
            }
            moodle.confirmed = true;
            moodle.checked = Some(now);
            self.save_moodle(Some(&moodle))?;
        }
        Ok(report)
    }

    fn write_schedule(
        &mut self,
        semester: i64,
        new: &NewSchedule,
        choice: &Choice,
        report: &mut SyncReport,
    ) -> Result<()> {
        if self.last_schedule(semester)?.is_none() {
            return Ok(());
        }
        let request = match (choice, self.schedule_request(semester, &new.path)) {
            (Choice::Suggested, Err(_)) => return Ok(()),
            (Choice::Suggested, Ok((_, change))) if change.risky => return Ok(()),
            (Choice::Picked { schedule: false, .. }, _) => None,
            (_, request) => Some(request?).filter(|(_, change)| !still(&change.summary)),
        };
        if let Some((request, _)) = request {
            report.schedule = Some(self.apply_import(semester, &request, false)?);
        }
        self.remember_schedule(semester, new.file.clone())
    }

    /// Запам'ятовує, з якого файлу платформи оновлювати розклад семестру.
    pub fn remember_schedule(&mut self, semester: i64, file: ScheduleFile) -> Result<()> {
        if let Some(mut moodle) = self.moodle()? {
            moodle.schedules.insert(semester, file);
            self.save_moodle(Some(&moodle))?;
        }
        Ok(())
    }

    /// Предмети разом із прочитаними курсами.
    fn moodle_pairs<'a>(&self, snapshot: &'a Snapshot) -> Result<Vec<(i64, &'a Course)>> {
        let links = self.moodle_links(snapshot.semester, &snapshot.courses)?;
        Ok(links.iter().filter_map(|l| Some((l.subject_id, snapshot.loaded.get(&l.course_id?)?))).collect())
    }

    pub(super) fn moodle_local(&self, subject: i64) -> Result<plan::Local> {
        let (kind, start, end) = self.db.query_row(
            "SELECT s.kind, m.start_date, m.end_date FROM subjects s JOIN semesters m ON m.id = s.semester_id
             WHERE s.id = ?1",
            [subject],
            |r| Ok((r.get(0)?, super::date(r, 1)?, super::date(r, 2)?)),
        )?;
        let topics = self
            .topics(subject)?
            .into_iter()
            .map(|t| LocalTopic { id: t.id, number: t.number, title: t.title, date: t.date })
            .collect();
        let rows = |sql: &str| -> Result<Vec<LocalFile>> {
            let mut query = self.db.prepare(sql)?;
            let rows = query.query_map([subject], |r| {
                Ok(LocalFile { topic: r.get(0)?, task: r.get(1)?, work: r.get(2)?, name: r.get(3)?, size: r.get(4)? })
            })?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        };
        let mut files = rows(
            "SELECT f.topic_id, NULL, f.role = 'work', f.name, f.size
             FROM topic_files f JOIN topics t ON t.id = f.topic_id
             WHERE t.subject_id = ?1 AND f.url IS NULL ORDER BY f.id",
        )?;
        files.extend(rows(
            "SELECT t.topic_id, t.id, 0, f.name, f.size FROM task_files f JOIN tasks t ON t.id = f.task_id
             WHERE t.subject_id = ?1 AND f.url IS NULL ORDER BY f.id",
        )?);
        let mut query = self.db.prepare("SELECT DISTINCT date FROM events WHERE subject_id = ?1 ORDER BY date")?;
        let lessons = query.query_map([subject], |r| super::date(r, 0))?.collect::<rusqlite::Result<_>>()?;
        let mut query = self.db.prepare(
            "SELECT id, topic_id, title, trim(coalesce(due_date, '') || ' ' || coalesce(due_time, '')), status = 'done'
             FROM tasks WHERE subject_id = ?1 ORDER BY id",
        )?;
        let tasks = query
            .query_map([subject], |r| {
                Ok(LocalTask { id: r.get(0)?, topic: r.get(1)?, title: r.get(2)?, due: r.get(3)?, done: r.get(4)? })
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut query =
            self.db.prepare("SELECT id, task_id, title, unit, value, date FROM grades WHERE subject_id = ?1 ORDER BY id")?;
        let grades = query
            .query_map([subject], |r| {
                let mark = Mark { unit: Unit::from_id(&r.get::<_, String>(3)?), value: r.get(4)? };
                Ok(LocalGrade { id: r.get(0)?, task: r.get(1)?, title: r.get(2)?, mark, date: super::date(r, 5)? })
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut query =
            self.db.prepare("SELECT key, topic_id, task_id, value, grade_id FROM moodle_items WHERE subject_id = ?1")?;
        let known = query
            .query_map([subject], |r| {
                Ok((r.get(0)?, Known { topic: r.get(1)?, task: r.get(2)?, value: r.get(3)?, grade: r.get(4)? }))
            })?
            .collect::<rusqlite::Result<HashMap<_, _>>>()?;
        Ok(plan::Local { kind, semester: (start, end), lessons, topics, tasks, files, grades, known })
    }

    /// Записує прийняті зміни, а про відхилені пам'ятає, щоб не питати знову.
    /// `fetched` — де лежать завантажені файли, за адресою на платформі.
    fn moodle_apply(
        &mut self,
        subject: i64,
        plan: Plan,
        choice: &Choice,
        fetched: &HashMap<String, PathBuf>,
        report: &mut SyncReport,
    ) -> Result<()> {
        for (key, known) in &plan.matched {
            self.remember(subject, key, known, &known.value)?;
        }
        let mut created: HashMap<String, i64> = HashMap::new();
        for change in plan.changes {
            let mut decision = choice.decide(subject, &change);
            let missing = change.action.parent().is_some_and(|key| !created.contains_key(key))
                || change.action.files().iter().any(|f| !fetched.contains_key(&f.url));
            if missing && decision == Decision::Accept {
                decision = Decision::Later;
            }
            let target = match (decision, &change.action) {
                (Decision::Later, _) => continue,
                (Decision::Accept, action) => self.perform(subject, action, &created, fetched, report)?,
                // Зміна наявного запису: сам він нікуди не дівається.
                (Decision::Decline, Action::Rename { topic, .. }) => on_topic(*topic),
                (Decision::Decline, Action::TaskFile { task, .. } | Action::Due { task, .. } | Action::Done { task, .. }) => {
                    on_task(*task)
                }
                (Decision::Decline, Action::Regrade { grade, .. }) => on_grade(*grade),
                (Decision::Decline, _) => Known::default(),
            };
            let new = match &change.action {
                Action::Topic { .. } => target.topic,
                Action::Task { .. } => target.task,
                _ => None,
            };
            created.extend(new.map(|id| (change.key.clone(), id)));
            for (key, value) in &change.marks {
                self.remember(subject, key, &target, value)?;
            }
        }
        Ok(())
    }

    fn perform(
        &mut self,
        subject: i64,
        action: &Action,
        created: &HashMap<String, i64>,
        fetched: &HashMap<String, PathBuf>,
        report: &mut SyncReport,
    ) -> Result<Known> {
        let id = |place: &Place| match place {
            Place::Existing(id) => Some(*id),
            Place::New(key) => created.get(key).copied(),
        };
        let paths = |files: &[RemoteFile]| -> Result<Vec<PathBuf>> {
            files
                .iter()
                .map(|f| {
                    let path = fetched.get(&f.url).cloned();
                    path.ok_or_else(|| crate::Error::new(format!("Файл «{}» не завантажено.", f.name)))
                })
                .collect()
        };
        Ok(match action {
            Action::Topic { number, title, date } => {
                let input = TopicInput { number: Some(*number), title: title.clone(), date: *date };
                report.topics += 1;
                on_topic(self.create_topic(subject, &input)?)
            }
            Action::Rename { topic, title } => {
                if let Some(old) = self.topics(subject)?.into_iter().find(|t| t.id == *topic) {
                    let input = TopicInput { number: Some(old.number), title: title.clone(), date: old.date };
                    self.update_topic(*topic, &input)?;
                }
                on_topic(*topic)
            }
            Action::Material { topic, file } => {
                let topic = id(topic);
                if let Some(topic) = topic {
                    self.add_files(topic, Role::Material, None, &paths(std::slice::from_ref(file))?)?;
                    report.files += 1;
                }
                Known { topic, ..Default::default() }
            }
            Action::Task { topic, task } => {
                let files = paths(&task.files)?;
                let input = TaskInput {
                    topic_id: topic.as_ref().and_then(id),
                    title: task.title.clone(),
                    description: task.text.clone(),
                    due_date: task.due.map(|d| d.date()),
                    due_time: task.due.map(|d| d.format("%H:%M").to_string()),
                    status: if task.sent.is_some() { Status::Done } else { Status::Todo },
                    priority: 1,
                    remind_hours: None,
                    subtasks: Vec::new(),
                };
                let new = self.create_task(subject, &input)?;
                self.set_completed(new, task.sent)?;
                self.expect_reminder(new, task.due)?;
                if !files.is_empty() {
                    self.add_task_files(new, &files)?;
                }
                report.tasks += 1;
                report.files += files.len();
                on_task(new)
            }
            Action::TaskFile { task, file } => {
                self.add_task_files(*task, &paths(std::slice::from_ref(file))?)?;
                report.files += 1;
                on_task(*task)
            }
            Action::Due { task, due } => {
                self.set_task_due(*task, *due)?;
                self.expect_reminder(*task, Some(*due))?;
                report.due += 1;
                on_task(*task)
            }
            Action::Done { task, on } => {
                self.set_task_done(*task, true)?;
                self.set_completed(*task, Some(*on))?;
                report.done += 1;
                on_task(*task)
            }
            Action::Grade { task, title, mark, date } => {
                let input = GradeInput {
                    task_id: task.as_ref().and_then(id),
                    title: title.clone(),
                    unit: mark.unit,
                    value: mark.value,
                    date: *date,
                };
                report.grades += 1;
                on_grade(self.create_grade(subject, &input)?)
            }
            Action::Regrade { grade, mark } => {
                self.set_mark(*grade, mark.unit, mark.value)?;
                report.grades += 1;
                on_grade(*grade)
            }
        })
    }

    fn set_completed(&self, task: i64, on: Option<NaiveDate>) -> Result<()> {
        if let Some(on) = on {
            self.db.execute("UPDATE tasks SET completed_on = ?2 WHERE id = ?1", params![task, on.to_string()])?;
        }
        Ok(())
    }

    /// Про термін, який користувач увів сам, одразу не нагадуємо. Цей він ще не бачив, тож нагадаємо.
    fn expect_reminder(&self, task: i64, due: Option<NaiveDateTime>) -> Result<()> {
        if due.is_some_and(|due| due > Local::now().naive_local()) {
            self.db.execute("UPDATE tasks SET notified = NULL, seen = NULL WHERE id = ?1", [task])?;
        }
        Ok(())
    }

    fn remember(&self, subject: i64, key: &str, target: &Known, value: &str) -> Result<()> {
        self.db.execute(
            "INSERT INTO moodle_items (subject_id, key, topic_id, task_id, grade_id, value) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (subject_id, key) DO UPDATE
             SET topic_id = excluded.topic_id, task_id = excluded.task_id, grade_id = excluded.grade_id,
                 value = excluded.value",
            params![subject, key, target.topic, target.task, target.grade, value],
        )?;
        Ok(())
    }

    /// Запам'ятовує курс предмета й дає йому посилання «Сторінка предмета», якщо його ще немає.
    fn confirm_course(&mut self, site: &str, link: &Link) -> Result<()> {
        self.link_course(link.subject_id, link.course_id)?;
        if let Some(course) = link.course_id {
            self.db.execute(
                "UPDATE subjects SET url = ?2 WHERE id = ?1 AND url = ''",
                params![link.subject_id, format!("{site}/course/view.php?id={course}")],
            )?;
        }
        Ok(())
    }

    /// Файл, з якого розклад семестру імпортували востаннє.
    fn last_schedule(&self, semester: i64) -> Result<Option<String>> {
        Ok(self
            .db
            .query_row(
                "SELECT file_name FROM imports WHERE semester_id = ?1 ORDER BY id DESC LIMIT 1",
                [semester],
                |r| r.get(0),
            )
            .optional()?)
    }
}

fn on_topic(id: i64) -> Known {
    Known { topic: Some(id), ..Default::default() }
}

fn on_task(id: i64) -> Known {
    Known { task: Some(id), ..Default::default() }
}

fn on_grade(id: i64) -> Known {
    Known { grade: Some(id), ..Default::default() }
}

/// У розкладі нічого не змінилося.
fn still(summary: &Summary) -> bool {
    summary.added + summary.updated + summary.removed == 0
}

/// План змін. `declined` — запропонувати й відхилене, але вже без поради прийняти.
fn compare(course: &Course, mut local: plan::Local, declined: bool, now: NaiveDateTime) -> Plan {
    let mut refused = HashSet::new();
    if declined {
        local.known.retain(|key, known| {
            let keep = !known.declined();
            if !keep {
                refused.insert(key.clone());
            }
            keep
        });
    }
    let mut plan = plan::plan(course, &local, now);
    for change in &mut plan.changes {
        change.suggested &= !refused.contains(&change.key);
    }
    plan
}

fn view(change: &Change, plan: &Plan, local: &plan::Local) -> ChangeView {
    let topic = |id: i64| local.topics.iter().find(|t| t.id == id).map(|t| t.title.clone()).unwrap_or_default();
    let task = |id: i64| local.tasks.iter().find(|t| t.id == id).map(|t| t.title.clone()).unwrap_or_default();
    let place = |place: &Place| match place {
        Place::Existing(id) => topic(*id),
        Place::New(key) => plan
            .changes
            .iter()
            .find_map(|c| match &c.action {
                Action::Topic { title, .. } if c.key == *key => Some(title.clone()),
                _ => None,
            })
            .unwrap_or_default(),
    };
    let mut view = ChangeView {
        key: change.key.clone(),
        kind: change.action.kind(),
        title: String::new(),
        place: String::new(),
        number: None,
        date: None,
        due: None,
        grade: None,
        files: change.action.files().iter().map(|f| f.name.clone()).collect(),
        parent: change.action.parent().map(String::from),
        suggested: change.suggested,
    };
    match &change.action {
        Action::Topic { number, title, date } => {
            (view.title, view.number, view.date) = (title.clone(), Some(*number), *date);
        }
        Action::Rename { topic: id, title } => (view.title, view.place) = (title.clone(), topic(*id)),
        Action::Material { topic, file } => (view.title, view.place) = (file.name.clone(), place(topic)),
        Action::Task { topic, task } => {
            view.title = task.title.clone();
            view.place = topic.as_ref().map(place).unwrap_or_default();
            (view.due, view.date) = (task.due, task.sent);
        }
        Action::TaskFile { task: id, file } => (view.title, view.place) = (file.name.clone(), task(*id)),
        Action::Due { task: id, due } => (view.title, view.due) = (task(*id), Some(*due)),
        Action::Done { task: id, on } => (view.title, view.date) = (task(*id), Some(*on)),
        Action::Grade { title, mark, date, .. } => {
            (view.title, view.grade, view.date) = (title.clone(), Some(*mark), Some(*date));
        }
        Action::Regrade { grade: id, mark } => {
            let old = local.grades.iter().find(|g| g.id == *id);
            (view.title, view.grade) = (old.map(|g| g.title.clone()).unwrap_or_default(), Some(*mark));
        }
    }
    view
}
