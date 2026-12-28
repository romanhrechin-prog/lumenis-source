//! Імпорт розкладу з .xlsx (ТЗ, розділ 3.7).
//!
//! `grid` знає, де в таблиці дні, групи й години. `cell` розбирає текст однієї
//! клітинки. Тут результати поєднуються в курси з конкретними датами.

mod cell;
mod grid;

use crate::text::{diacritics, fold};
use crate::{Error, Result};
use chrono::{Datelike, NaiveDate, NaiveTime};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

pub use cell::Kind;

/// Чиї заняття імпортувати.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    /// `Specialization::id`
    pub specialization: String,
    /// Предмет (`SubgroupChoice::subject`) → номер підгрупи.
    #[serde(default)]
    pub subgroups: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Specialization {
    pub id: String,
    pub label: String,
}

/// Предмет, у якому клітинка поділена на підгрупи зі своїм часом і залом.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SubgroupChoice {
    pub subject: String,
    pub name: String,
    pub options: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Lesson {
    pub date: NaiveDate,
    #[serde(with = "hm")]
    pub start: NaiveTime,
    #[serde(with = "hm")]
    pub end: NaiveTime,
    pub room: Option<String>,
    pub online: bool,
    pub teacher: String,
    /// Звичайний час, якщо саме цього дня він інший: «16:05–18:35».
    pub usual_time: Option<String>,
    /// З ким разом; порожньо, якщо заняття лише для своєї групи.
    pub shared_with: Vec<String>,
}

/// Лекція й лабораторна одного предмета — два різні курси.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Course {
    /// Стабільний ключ «назва|тип» для повторного імпорту.
    pub key: String,
    pub name: String,
    pub kind: Kind,
    pub teacher: String,
    pub subgroup: Option<String>,
    pub shared_with: Vec<String>,
    /// Зміни часу чи форми, знайдені в тексті.
    pub exceptions: Vec<String>,
    pub notes: Vec<String>,
    pub lessons: Vec<Lesson>,
}

/// Текст, який не вдалося зрозуміти: його показуємо, а не губимо.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Warning {
    pub cell: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Schedule {
    pub sheet: String,
    pub title: String,
    pub specializations: Vec<Specialization>,
    /// Профіль, за яким зроблено добірку (зі значеннями за замовчуванням).
    pub profile: Profile,
    pub subgroups: Vec<SubgroupChoice>,
    pub courses: Vec<Course>,
    pub warnings: Vec<Warning>,
    /// Рядки під таблицею: пункти програми без дат.
    pub extras: Vec<String>,
}

/// Час у форматі «ГГ:ХХ».
pub mod hm {
    use chrono::NaiveTime;
    use serde::Serializer;

    pub fn serialize<S: Serializer>(t: &NaiveTime, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&t.format("%H:%M").to_string())
    }
}

fn span(start: NaiveTime, end: NaiveTime) -> String {
    format!("{}–{}", start.format("%H:%M"), end.format("%H:%M"))
}

/// Навчальний рік починається у вересні, тож січень належить до другого року.
fn full_date((day, month): (u32, u32), first_year: i32) -> Option<NaiveDate> {
    let year = if month >= 9 { first_year } else { first_year + 1 };
    NaiveDate::from_ymd_opt(year, month, day)
}

/// Читає файл і добирає заняття за профілем.
///
/// `fallback_year` — перший рік навчального року на випадок, якщо у файлі
/// немає напису «rok akademicki 2026/2027».
pub fn read(path: &Path, profile: Option<&Profile>, fallback_year: i32) -> Result<Schedule> {
    let grid = grid::Grid::open(path)?;
    let first_year = grid.first_year.unwrap_or(fallback_year);

    let specializations = grid.specializations();
    let mut profile = profile.cloned().unwrap_or_default();
    if !specializations.iter().any(|s| s.id == profile.specialization) {
        profile.specialization = specializations
            .first()
            .map(|s| s.id.clone())
            .ok_or_else(|| Error::new("У файлі не знайдено груп під днями тижня."))?;
    }

    let parsed: Vec<_> = grid
        .cells
        .iter()
        .map(|c| (c, cell::parse(&c.text)))
        .collect();
    let names = best_names(parsed.iter().flat_map(|(_, p)| &p.entries));

    let mut warnings = Vec::new();
    let mut subgroups: Vec<SubgroupChoice> = Vec::new();
    let mut courses: Vec<Course> = Vec::new();

    for (source, parsed) in &parsed {
        if !source.is_for(&profile.specialization) {
            continue;
        }
        let shared_with = source.shared_with(&profile.specialization);
        let mut warn = |text: String| {
            warnings.push(Warning {
                cell: source.address.clone(),
                text,
            })
        };
        parsed.unknown.iter().cloned().for_each(&mut warn);

        for entry in &parsed.entries {
            let subject = fold(&entry.name);
            let name = names[&subject].clone();
            entry.unknown.iter().cloned().for_each(&mut warn);

            let subgroup = pick_subgroup(entry, &subject, &name, &mut profile, &mut subgroups);
            let details = match &subgroup {
                Some(n) => entry.with_subgroup(n),
                None => entry.common.clone(),
            };
            let usual = (
                details.change.start.unwrap_or(source.start),
                details.change.end.unwrap_or(source.end),
            );
            let mut lessons = Vec::new();
            let mut exceptions = Vec::new();

            for &day in details.dates.iter().chain(details.extra.iter().map(|(d, _)| d)) {
                let Some(date) = full_date(day, first_year) else {
                    warn(format!("Неможлива дата {:02}.{:02}", day.0, day.1));
                    continue;
                };
                if date.weekday() != source.weekday {
                    warn(format!(
                        "{} — {}: дата не збігається з днем тижня в таблиці",
                        name,
                        date.format("%d.%m.%Y")
                    ));
                }
                let mut lesson = Lesson {
                    date,
                    start: usual.0,
                    end: usual.1,
                    room: details.change.room.clone(),
                    online: details.change.online.unwrap_or(false),
                    teacher: details.teacher.clone(),
                    usual_time: None,
                    shared_with: shared_with.clone(),
                };
                for (since, change) in &details.since {
                    if full_date(*since, first_year).is_some_and(|since| date >= since) {
                        change.apply(&mut lesson);
                    }
                }
                let regular = (lesson.start, lesson.end);
                let special = details.on_days.iter().chain(&details.extra);
                for (_, change) in special.filter(|(d, _)| *d == day) {
                    change.apply(&mut lesson);
                }
                if (lesson.start, lesson.end) != regular {
                    let regular = span(regular.0, regular.1);
                    exceptions.push(format!(
                        "{}: {} замість {regular}",
                        date.format("%d.%m"),
                        span(lesson.start, lesson.end),
                    ));
                    lesson.usual_time = Some(regular);
                }
                if lesson.online && details.change.online != Some(true) {
                    exceptions.push(format!("{}: онлайн", date.format("%d.%m")));
                }
                if lesson.end <= lesson.start {
                    warn(format!(
                        "{name} — {}: кінець раніше за початок ({})",
                        date.format("%d.%m.%Y"),
                        span(lesson.start, lesson.end)
                    ));
                    continue;
                }
                lessons.push(lesson);
            }
            for ((day, month), change) in &details.since {
                let start = change.start.unwrap_or(usual.0);
                let end = change.end.unwrap_or(usual.1);
                exceptions.push(format!("з {day:02}.{month:02}: {}", span(start, end)));
            }
            for (day, _) in &details.on_days {
                if !details.dates.contains(day) {
                    warn(format!(
                        "{name}: зміна на {:02}.{:02}, але цієї дати немає у списку",
                        day.0, day.1
                    ));
                }
            }
            if lessons.is_empty() {
                warn(format!("{name}: не знайдено жодної дати"));
            }

            merge_course(
                &mut courses,
                Course {
                    key: format!("{subject}|{}", entry.kind.id()),
                    name,
                    kind: entry.kind,
                    teacher: details.teacher,
                    subgroup,
                    shared_with: shared_with.clone(),
                    exceptions,
                    notes: details.notes,
                    lessons,
                },
            );
        }
    }

    for course in &mut courses {
        course.lessons.sort_by_key(|l| (l.date, l.start));
        course.lessons.dedup_by_key(|l| (l.date, l.start));
    }
    courses.sort_by(|a, b| (fold(&a.name), a.kind).cmp(&(fold(&b.name), b.kind)));

    Ok(Schedule {
        sheet: grid.sheet,
        title: grid.title,
        specializations,
        profile,
        subgroups,
        courses,
        warnings,
        extras: grid.extras,
    })
}

/// Для кожного курсу бере найправильніше написану назву з усього файлу.
fn best_names<'a>(entries: impl Iterator<Item = &'a cell::Entry>) -> HashMap<String, String> {
    let mut best: HashMap<String, String> = HashMap::new();
    for entry in entries {
        let name = best.entry(fold(&entry.name)).or_default();
        if name.is_empty() || diacritics(&entry.name) > diacritics(name) {
            *name = entry.name.clone();
        }
    }
    best
}

/// Визначає підгрупу для клітинки й запам'ятовує, що її можна вибрати.
fn pick_subgroup(
    entry: &cell::Entry,
    subject: &str,
    name: &str,
    profile: &mut Profile,
    choices: &mut Vec<SubgroupChoice>,
) -> Option<String> {
    let options: Vec<String> = entry.subgroups.iter().map(|(n, _)| n.clone()).collect();
    let first = options.first()?.clone();
    let chosen = profile
        .subgroups
        .entry(subject.to_string())
        .or_insert_with(|| first.clone());
    if !options.contains(chosen) {
        *chosen = first;
    }
    let chosen = chosen.clone();
    if !choices.iter().any(|c| c.subject == subject) {
        choices.push(SubgroupChoice {
            subject: subject.to_string(),
            name: name.to_string(),
            options,
        });
    }
    Some(chosen)
}

/// Один курс може займати кілька клітинок: додаткові дати стоять окремо.
fn merge_course(courses: &mut Vec<Course>, new: Course) {
    let Some(old) = courses.iter_mut().find(|c| c.key == new.key) else {
        courses.push(new);
        return;
    };
    if old.teacher.is_empty() {
        old.teacher = new.teacher;
    }
    old.lessons.extend(new.lessons);
    old.exceptions.extend(new.exceptions);
    for note in new.notes {
        if !old.notes.contains(&note) {
            old.notes.push(note);
        }
    }
    for group in new.shared_with {
        if !old.shared_with.contains(&group) {
            old.shared_with.push(group);
        }
    }
}
