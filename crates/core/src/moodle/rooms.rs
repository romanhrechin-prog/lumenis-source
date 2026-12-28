//! Кімнати онлайн-занять: які є в курсі й котра з них потрібна саме для цього заняття.
//!
//! Одні викладачі мають сталу кімнату на весь семестр («Sala wykładowa»), інші створюють нову
//! на кожне заняття, а довгу лекцію ділять на «cz. 1» і «cz. 2». День видно з назви кімнати
//! або розділу, а якщо його там немає — з теми чи порядкового номера заняття.

use super::plan::Local;
use super::titles::{is_exam, is_shelf};
use super::{Course, Module, Section};
use chrono::{Datelike, NaiveDate, NaiveDateTime, NaiveTime};
use regex::Regex;
use std::sync::LazyLock;

#[derive(Debug, Clone, PartialEq)]
pub struct Room {
    /// Елемент курсу, якщо це кімната BigBlueButton: про неї платформа знає, чи вже можна ввійти.
    pub module: Option<i64>,
    pub name: String,
    pub url: String,
    /// `None` — стала кімната для всіх занять.
    pub date: Option<NaiveDate>,
    pub time: Option<NaiveTime>,
}

/// Сервіси, посилання на які викладачі додають замість кімнати платформи.
const SERVICES: [&str; 6] =
    ["zoom.us", "teams.microsoft.com", "teams.live.com", "meet.google.com", "webex.com", "meet.jit.si"];

fn is_meeting(url: &str) -> bool {
    let host = url.split("://").nth(1).and_then(|rest| rest.split(['/', '?', '#']).next()).unwrap_or_default();
    let host = host.to_lowercase();
    SERVICES.iter().any(|s| host == *s || host.ends_with(&format!(".{s}")))
}

fn address(module: &Module) -> Option<(Option<i64>, String)> {
    match module.kind.as_str() {
        "bigbluebuttonbn" => Some((Some(module.id), module.url.clone()?)),
        "url" => module.target.clone().filter(|url| is_meeting(url)).map(|url| (None, url)),
        _ => None,
    }
}

/// День у назві. Рік викладачі часом пропускають або пишуть з опискою.
fn day(name: &str, (start, end): (NaiveDate, NaiveDate)) -> Option<NaiveDate> {
    static WORDS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(\d{1,2})\s+(stycz|lut|mar|kwie|maj|czerw|lip|sierp|wrze|pa[źz]dz|listop|grud)\p{L}*").unwrap()
    });
    if let Some(date) = super::titles::date(name) {
        return Some(date);
    }
    let found = WORDS.captures(name)?;
    let stem = crate::text::fold(&found[2]);
    let months = ["stycz", "lut", "mar", "kwie", "maj", "czerw", "lip", "sierp", "wrze", "pazdz", "listop", "grud"];
    let month = months.iter().position(|m| *m == stem)? as u32 + 1;
    let on = |year| NaiveDate::from_ymd_opt(year, month, found[1].parse().ok()?);
    // Сесія буває вже після кінця семестру.
    (start.year()..=end.year()).filter_map(on).find(|d| *d >= start)
}

fn time(name: &str) -> Option<NaiveTime> {
    static HOUR: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)(?:\bgodz\w*[\s.:]*(\d{1,2})[.:](\d{2})|\b(\d{1,2}):(\d{2}))\b").unwrap());
    let found = HOUR.captures(name)?;
    let part = |a: usize, b: usize| found.get(a).or(found.get(b))?.as_str().parse().ok();
    NaiveTime::from_hms_opt(part(1, 3)?, part(2, 4)?, 0)
}

/// Усі кімнати курсу в тому порядку, у якому їх розставив викладач.
pub fn rooms(course: &Course, local: &Local) -> Vec<Room> {
    let mut sections: Vec<&Section> = course.sections.iter().collect();
    sections.sort_by_key(|s| s.number);
    let mut found = Vec::new();
    // Кімнати, про день яких нічого не написано.
    let mut silent = Vec::new();
    for section in sections {
        let of_section = day(&section.name, local.semester);
        for module in &section.modules {
            let Some((id, url)) = address(module) else { continue };
            let date = day(&module.name, local.semester).or(of_section);
            if date.is_none() {
                silent.push((found.len(), section));
            }
            found.push(Room {
                module: id,
                name: module.name.clone(),
                url,
                date,
                time: time(&module.name).or_else(|| time(&section.name)),
            });
        }
    }
    // Єдина така кімната — стала, хоч би де вона стояла. Решту впізнаємо за розділом.
    let only = silent.len() == 1;
    let mut lost = Vec::new();
    for (at, section) in silent {
        let exam = is_exam(&section.name) || is_exam(&found[at].name);
        if !exam && (only || section.number == 0 || is_shelf(&section.name)) {
            continue;
        }
        match lesson_day(section, local) {
            Some(date) => found[at].date = Some(date),
            // Невідомо, до якого заняття вона належить: краще нічого, ніж чужа кімната.
            None => lost.push(at),
        }
    }
    let mut at = 0;
    found.retain(|room| {
        let keep = !lost.contains(&at) && room.date.is_none_or(|d| d >= local.semester.0);
        at += 1;
        keep
    });
    found
}

/// День теми, якою став розділ, а якщо теми немає — день заняття з таким номером.
fn lesson_day(section: &Section, local: &Local) -> Option<NaiveDate> {
    let topic = local.known.get(&format!("section:{}", section.id)).and_then(|k| k.topic);
    let topic = local.topics.iter().find(|t| Some(t.id) == topic);
    topic.and_then(|t| t.date).or_else(|| {
        let at = usize::try_from(section.number).ok()?.checked_sub(1)?;
        local.lessons.get(at).copied()
    })
}

/// Заняття, для якого шукаємо кімнату.
#[derive(Debug, Clone, Copy)]
pub struct Lesson {
    pub date: NaiveDate,
    pub start: NaiveTime,
    pub end: NaiveTime,
    /// Котре це заняття предмета за день і скільки їх того дня.
    pub place: (usize, usize),
}

/// Кімнати для заняття: перша найімовірніша, далі інші того самого дня.
/// Стала кімната підходить лише тоді, коли для цього дня окремої немає.
pub fn choose<'a>(rooms: &'a [Room], lesson: &Lesson, now: NaiveDateTime) -> Vec<&'a Room> {
    let mut found: Vec<&Room> = rooms.iter().filter(|r| r.date == Some(lesson.date)).collect();
    if found.is_empty() {
        return rooms.iter().filter(|r| r.date.is_none()).collect();
    }
    if found.iter().any(|r| r.time.is_some()) {
        let far = |r: &Room| r.time.map_or(i64::MAX, |t| (t - lesson.start).num_minutes().abs());
        found.sort_by_key(|r| far(r));
        return found;
    }
    let (at, of) = lesson.place;
    let best = if of > 1 { at * found.len() / of } else { part(lesson, found.len(), now) };
    let best = found.remove(best.min(found.len() - 1));
    found.insert(0, best);
    found
}

/// Котра з рівних частин заняття триває зараз.
fn part(lesson: &Lesson, parts: usize, now: NaiveDateTime) -> usize {
    let passed = (now - lesson.date.and_time(lesson.start)).num_minutes();
    let length = (lesson.end - lesson.start).num_minutes().max(1);
    if passed <= 0 || passed >= length { 0 } else { passed as usize * parts / length as usize }
}

#[cfg(test)]
mod tests {
    use super::super::plan::{Known, LocalTopic};
    use super::*;

    fn on(month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(if month < 9 { 2027 } else { 2026 }, month, day).unwrap()
    }

    fn at(hour: u32, minute: u32) -> NaiveTime {
        NaiveTime::from_hms_opt(hour, minute, 0).unwrap()
    }

    fn course(sections: &[(&str, &[&str])]) -> Course {
        let mut id = 0;
        let sections = sections.iter().enumerate().map(|(number, (name, rooms))| Section {
            id: 100 + number as i64,
            number: number as i64,
            name: name.to_string(),
            modules: rooms
                .iter()
                .map(|name| {
                    id += 1;
                    Module {
                        id,
                        kind: "bigbluebuttonbn".into(),
                        name: name.to_string(),
                        url: Some(format!("https://p/{id}")),
                        ..Default::default()
                    }
                })
                .collect(),
        });
        Course { id: 1, sections: sections.collect(), grades: Vec::new() }
    }

    fn local(lessons: &[NaiveDate]) -> Local {
        Local { semester: (on(10, 1), on(2, 15)), lessons: lessons.into(), ..Default::default() }
    }

    fn names<'a>(rooms: &'a [Room], date: NaiveDate, now: NaiveTime, place: (usize, usize)) -> Vec<&'a str> {
        let lesson = Lesson { date, start: at(12, 0), end: at(15, 0), place };
        choose(rooms, &lesson, date.and_time(now)).into_iter().map(|r| r.name.as_str()).collect()
    }

    #[test]
    fn dates_come_from_the_room_then_from_its_section() {
        let found = rooms(
            &course(&[
                ("Ogólne", &[]),
                ("Temat 1", &["Wykład (02.10.2026 r.)", "Wykład (23.10.02026 r.)", "Wykład (6.11.2025)"]),
                ("Wykład 5 (11.12.2026) ST", &["cz. 1", "cz. 2"]),
                ("Ostatni termin zaliczenia 22 grudzień godz. 19:30", &["Zaliczenie"]),
                ("Wykład 6", &["za 4.12.2026 godz. 17.00-18.35"]),
            ]),
            &local(&[]),
        );
        let days: Vec<_> = found.iter().map(|r| (r.date.unwrap(), r.time)).collect();
        assert_eq!(
            days,
            [
                (on(10, 2), None),
                (on(10, 23), None),
                (on(12, 11), None),
                (on(12, 11), None),
                (on(12, 22), Some(at(19, 30))),
                (on(12, 4), Some(at(17, 0))),
            ]
        );
    }

    #[test]
    fn a_permanent_room_serves_days_without_their_own() {
        let found = rooms(&course(&[("Ogólne", &["Sala wykładowa"]), ("Temat 1", &["9.10.2026"])]), &local(&[]));
        assert_eq!(names(&found, on(10, 2), at(12, 0), (0, 1)), ["Sala wykładowa"]);
        assert_eq!(names(&found, on(10, 9), at(12, 0), (0, 1)), ["9.10.2026"]);
        // Єдина кімната без дати теж стала, навіть коли стоїть у розділі теми.
        let found = rooms(&course(&[("Ogólne", &[]), ("Temat 1", &["Zajęcia"])]), &local(&[on(10, 2)]));
        assert_eq!(found[0].date, None);
    }

    #[test]
    fn rooms_without_dates_follow_their_topic() {
        let course = course(&[("Ogólne", &[]), ("Wstęp", &["Wykład A"]), ("Figma", &["Wykład B"]), ("Egzamin", &["C"])]);
        let mut local = local(&[on(10, 7), on(10, 14)]);
        local.topics.push(LocalTopic { id: 5, number: 2, title: "Figma".into(), date: Some(on(10, 21)) });
        local.known.insert("section:102".into(), Known { topic: Some(5), ..Default::default() });
        let found = rooms(&course, &local);
        assert_eq!(names(&found, on(10, 7), at(12, 0), (0, 1)), ["Wykład A"]);
        assert_eq!(names(&found, on(10, 21), at(12, 0), (0, 1)), ["Wykład B"]);
        assert!(names(&found, on(10, 14), at(12, 0), (0, 1)).is_empty());
    }

    #[test]
    fn parts_of_one_lecture_change_during_it() {
        let found = rooms(&course(&[("Ogólne", &[]), ("W 5 (11.12.2026)", &["cz. 1", "cz. 2", "cz. 3"])]), &local(&[]));
        let day = on(12, 11);
        assert_eq!(names(&found, day, at(11, 50), (0, 1)), ["cz. 1", "cz. 2", "cz. 3"]);
        assert_eq!(names(&found, day, at(13, 30), (0, 1)), ["cz. 2", "cz. 1", "cz. 3"]);
        assert_eq!(names(&found, day, at(14, 50), (0, 1))[0], "cz. 3");
        // Два окремі заняття того дня: у другого своя частина.
        assert_eq!(names(&found, day, at(8, 0), (1, 2))[0], "cz. 2");
    }

    #[test]
    fn hours_in_names_win_over_order() {
        let rooms = rooms(&course(&[("Ogólne", &["2.10.2026 godz. 16.05", "2.10.2026 godz 12.00"])]), &local(&[]));
        assert_eq!(names(&rooms, on(10, 2), at(8, 0), (0, 1))[0], "2.10.2026 godz 12.00");
    }

    #[test]
    fn only_meeting_services_count_as_rooms() {
        assert!(is_meeting("https://us02web.zoom.us/j/1") && is_meeting("https://teams.microsoft.com/l/meetup"));
        assert!(!is_meeting("https://youtube.com/zoom.us") && !is_meeting("https://notzoom.us/j"));
    }
}
