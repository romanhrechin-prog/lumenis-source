//! Розбір тексту клітинки: назва, тип, викладач, дати, винятки, аудиторія.

use super::Lesson;
use crate::text::{collapse, fold};
use chrono::NaiveTime;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Lecture,
    Lab,
    Exercise,
    Workshop,
    Language,
    Other,
}

impl Kind {
    pub fn id(self) -> &'static str {
        match self {
            Kind::Lecture => "lecture",
            Kind::Lab => "lab",
            Kind::Exercise => "exercise",
            Kind::Workshop => "workshop",
            Kind::Language => "language",
            Kind::Other => "other",
        }
    }

    fn from_polish(word: &str) -> Self {
        match fold(word).get(..4) {
            Some("wykl") => Kind::Lecture,
            Some("labo") => Kind::Lab,
            Some("cwic") => Kind::Exercise,
            Some("wars") => Kind::Workshop,
            Some("lekt") => Kind::Language,
            _ => Kind::Other,
        }
    }
}

/// День і місяць, як у файлі: рік там не вказано.
pub type Day = (u32, u32);

/// Що саме змінюється: час, зал або форма заняття.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Change {
    pub start: Option<NaiveTime>,
    pub end: Option<NaiveTime>,
    pub room: Option<String>,
    pub online: Option<bool>,
}

impl Change {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    fn merge(&mut self, other: Change) {
        self.start = other.start.or(self.start);
        self.end = other.end.or(self.end);
        self.online = other.online.or(self.online);
        if other.room.is_some() {
            self.room = other.room;
        }
    }

    pub fn apply(&self, lesson: &mut Lesson) {
        lesson.start = self.start.unwrap_or(lesson.start);
        lesson.end = self.end.unwrap_or(lesson.end);
        if let Some(room) = &self.room {
            lesson.room = Some(room.clone());
        }
        if let Some(online) = self.online {
            lesson.online = online;
            if online {
                lesson.room = None;
            }
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Details {
    pub teacher: String,
    pub dates: Vec<Day>,
    pub change: Change,
    /// «od 02.11 zajęcia w godz. …»
    pub since: Vec<(Day, Change)>,
    /// «w dniu 18.01 zajęcia w godz. …»
    pub on_days: Vec<(Day, Change)>,
    /// «+10.12 w godz. …»
    pub extra: Vec<(Day, Change)>,
    pub notes: Vec<String>,
}

#[derive(Debug)]
pub struct Entry {
    pub name: String,
    pub kind: Kind,
    pub common: Details,
    pub subgroups: Vec<(String, Details)>,
    pub unknown: Vec<String>,
}

impl Entry {
    /// Спільні дані клітинки, доповнені даними підгрупи.
    pub fn with_subgroup(&self, number: &str) -> Details {
        let mut all = self.common.clone();
        let Some((_, own)) = self.subgroups.iter().find(|(n, _)| n == number) else {
            return all;
        };
        let own = own.clone();
        if !own.teacher.is_empty() {
            all.teacher = own.teacher;
        }
        all.change.merge(own.change);
        all.dates.extend(own.dates);
        all.since.extend(own.since);
        all.on_days.extend(own.on_days);
        all.extra.extend(own.extra);
        all.notes.extend(own.notes);
        all
    }
}

#[derive(Debug, Default)]
pub struct Parsed {
    pub entries: Vec<Entry>,
    /// Рядки до першої назви предмета.
    pub unknown: Vec<String>,
}

macro_rules! pattern {
    ($name:ident, $re:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($re).unwrap());
    };
}

pattern!(HEADER, r"(?i)^(?:Sp\.:\s*)?(.+?)\s*[-–]\s*(wykład|laborator\w*|ćwiczenia|warsztat\w*|lektorat|seminarium|konwersatorium|projekt)\b(.*)$");
pattern!(SUBGROUP, r"(?i)^gr\.?\s*(\d+)\s*[-–:]\s*(.*)$");
pattern!(DATE, r"\b(\d{1,2})\.(\d{1,2})\b(?:\.?20\d{2}\b)?");
pattern!(DATES_LABEL, r"(?i)^dat[ya]\s*:");
pattern!(SINCE, r"(?i)^od\s+(?:dnia\s+)?(\d{1,2}\.\d{1,2})\b(.*)$");
pattern!(ON_DAYS, r"(?i)^w\s+(?:dniu|dniach|dn\.?)\s+((?:\d{1,2}\.\d{1,2}[\s,.i]*)+)(.*)$");
pattern!(EXTRA, r"^\+\s*((?:\d{1,2}\.\d{1,2}[\s,.i]*)+)(.*)$");
pattern!(HOURS, r"(?i)w\s+godz\.?\s*(\d{1,2})[:.](\d{2})\s*[-–]\s*(\d{1,2})[:.](\d{2})");
pattern!(FROM_HOUR, r"(?i)od\s+godz\.?\s*(\d{1,2})[:.](\d{2})");
pattern!(ONLINE, r"(?i)\bon[- ]?line\b");
pattern!(ON_SITE, r"(?i)w siedzibie uczelni");
pattern!(ROOM, r"(?i)\bsala\s+(\S+)");
pattern!(FILLER, r"(?i)\b(zajęcia|w formie)\b");
pattern!(TEACHER, r"(?i)^(mgr|dr|prof|inż|lic|hab)\b");

fn days(text: &str) -> Vec<Day> {
    let mut found = Vec::new();
    for c in DATE.captures_iter(text) {
        if let (Ok(day), Ok(month)) = (c[1].parse(), c[2].parse()) {
            if !found.contains(&(day, month)) {
                found.push((day, month));
            }
        }
    }
    found
}

/// Чи є в рядку щось, окрім дат і розділових знаків.
fn only_dates(text: &str) -> bool {
    DATE.is_match(text) && !DATE.replace_all(text, "").chars().any(char::is_alphanumeric)
}

/// Розбирає «zajęcia w godz. …», «sala …», «on-line». `None`, якщо лишився
/// незрозумілий текст або не знайдено нічого.
fn change(text: &str) -> Option<Change> {
    let mut found = Change::default();
    let time = |h: &str, m: &str| NaiveTime::from_hms_opt(h.parse().ok()?, m.parse().ok()?, 0);
    if let Some(c) = HOURS.captures(text) {
        found.start = Some(time(&c[1], &c[2])?);
        found.end = Some(time(&c[3], &c[4])?);
    } else if let Some(c) = FROM_HOUR.captures(text) {
        found.start = Some(time(&c[1], &c[2])?);
    }
    if ONLINE.is_match(text) {
        found.online = Some(true);
    } else if ON_SITE.is_match(text) {
        found.online = Some(false);
    }
    if let Some(c) = ROOM.captures(text) {
        found.room = Some(c[1].trim_end_matches([',', ';']).to_string());
    }

    let mut rest = text.to_string();
    for re in [&HOURS, &FROM_HOUR, &ONLINE, &ON_SITE, &ROOM, &FILLER] {
        rest = re.replace_all(&rest, "").into_owned();
    }
    (!found.is_empty() && !rest.chars().any(char::is_alphanumeric)).then_some(found)
}

impl Details {
    /// Повертає `false`, якщо рядок не вдалося зрозуміти.
    fn read_line(&mut self, line: &str) -> bool {
        if let Some(label) = DATES_LABEL.find(line) {
            let rest = &line[label.end()..];
            self.dates.extend(days(rest));
            return only_dates(rest);
        }
        if only_dates(line) && !line.starts_with('+') {
            self.dates.extend(days(line));
            return true;
        }
        if let Some(c) = SINCE.captures(line) {
            let Some(change) = change(&c[2]) else { return false };
            self.since.extend(days(&c[1]).into_iter().map(|d| (d, change.clone())));
            return true;
        }
        if let Some(c) = ON_DAYS.captures(line) {
            let Some(change) = change(&c[2]) else { return false };
            self.on_days.extend(days(&c[1]).into_iter().map(|d| (d, change.clone())));
            return true;
        }
        if let Some(c) = EXTRA.captures(line) {
            let rest = c[2].trim();
            let change = if rest.is_empty() { Some(Change::default()) } else { change(rest) };
            let Some(change) = change else { return false };
            self.extra.extend(days(&c[1]).into_iter().map(|d| (d, change.clone())));
            return true;
        }
        if line.starts_with('+') {
            self.notes.push(line.to_string());
            return true;
        }
        if let Some(change) = change(line) {
            self.change.merge(change);
            return true;
        }
        if self.teacher.is_empty() && TEACHER.is_match(line) {
            self.teacher = line.to_string();
            return true;
        }
        false
    }
}

pub fn parse(text: &str) -> Parsed {
    let mut parsed = Parsed::default();
    for line in text.lines().map(collapse).filter(|l| !l.is_empty()) {
        if let Some(c) = HEADER.captures(&line) {
            let mut common = Details::default();
            if ONLINE.is_match(&c[3]) {
                common.change.online = Some(true);
            }
            parsed.entries.push(Entry {
                name: c[1].to_string(),
                kind: Kind::from_polish(&c[2]),
                common,
                subgroups: Vec::new(),
                unknown: Vec::new(),
            });
            continue;
        }
        let Some(entry) = parsed.entries.last_mut() else {
            parsed.unknown.push(line);
            continue;
        };
        if let Some(c) = SUBGROUP.captures(&line) {
            let mut own = Details::default();
            for part in c[2].split(" - ").map(str::trim).filter(|p| !p.is_empty()) {
                if !own.read_line(part) {
                    entry.unknown.push(line.clone());
                }
            }
            entry.subgroups.push((c[1].to_string(), own));
            continue;
        }
        let details = match entry.subgroups.last_mut() {
            Some((_, own)) => own,
            None => &mut entry.common,
        };
        if !details.read_line(&line) {
            entry.unknown.push(line);
        }
    }
    parsed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(h: u32, m: u32) -> NaiveTime {
        NaiveTime::from_hms_opt(h, m, 0).unwrap()
    }

    fn one(text: &str) -> Entry {
        let mut parsed = parse(text);
        assert_eq!(parsed.entries.len(), 1, "{parsed:?}");
        parsed.entries.remove(0)
    }

    #[test]
    fn reads_plain_cell() {
        let e = one("Sp.: Programowanie baz danych - laboratorium 40h\ndr Anna Nowak, prof. ABC\ndaty: 06.10, 13.10\nsala 211\nzajęcia w siedzibie Uczelni");
        assert_eq!(e.name, "Programowanie baz danych");
        assert_eq!(e.kind, Kind::Lab);
        assert_eq!(e.common.teacher, "dr Anna Nowak, prof. ABC");
        assert_eq!(e.common.dates, [(6, 10), (13, 10)]);
        assert_eq!(e.common.change.room.as_deref(), Some("211"));
        assert_eq!(e.common.change.online, Some(false));
        assert!(e.unknown.is_empty());
    }

    #[test]
    fn keeps_dashes_inside_name() {
        let e = one("Sp.: Analiza zestawów danych - programowanie - Data Set - laboratorium 30h\ndaty: 08.10");
        assert_eq!(e.name, "Analiza zestawów danych - programowanie - Data Set");
    }

    #[test]
    fn tolerates_typos_in_dates() {
        let e = one("X - wykład 5h\ndaty: 16.11,, 30.11, 14.12. 21.12\n18.01");
        assert_eq!(e.common.dates, [(16, 11), (30, 11), (14, 12), (21, 12), (18, 1)]);
        assert!(e.unknown.is_empty());
    }

    #[test]
    fn reads_every_kind_of_exception() {
        let e = one("X - wykład 5h\ndaty: 02.11, 18.01\nod 02.11 zajęcia w godz. 17:00-18:35\nw dniach 18.01, 19.01 zajęcia w godz. 9:05-12:30\nw dn. 14.10 zajęcia w formie on-line\n+10.12 w godz. 8:00-8:45\n+5h w terminie ustalonym\nzajęcia od godz. 13:40");
        let d = &e.common;
        assert_eq!((d.since[0].0, d.since[0].1.start), ((2, 11), Some(t(17, 0))));
        assert_eq!(d.on_days.len(), 3);
        assert_eq!(d.on_days[1].1.end, Some(t(12, 30)));
        assert_eq!(d.on_days[2].1.online, Some(true));
        assert_eq!((d.extra[0].0, d.extra[0].1.end), ((10, 12), Some(t(8, 45))));
        assert_eq!(d.notes, ["+5h w terminie ustalonym"]);
        assert_eq!((d.change.start, d.change.end), (Some(t(13, 40)), None));
        assert!(e.unknown.is_empty());
    }

    #[test]
    fn splits_subgroups() {
        let e = one("Język angielski - lektorat 15h\ngr.1 -  mgr A B - sala 122\ndaty: 22.10\nzajęcia w godz. 8:00-9:30\ngr.2 - mgr C D - sala 224A\ndaty: 29.10\nzajęcia w godz. 8:50 - 10:45");
        let second = e.with_subgroup("2");
        assert_eq!(second.teacher, "mgr C D");
        assert_eq!(second.dates, [(29, 10)]);
        assert_eq!(second.change.room.as_deref(), Some("224A"));
        assert_eq!(second.change.end, Some(t(10, 45)));
        assert_eq!(e.with_subgroup("1").dates, [(22, 10)]);
    }

    #[test]
    fn splits_two_courses_in_one_cell() {
        let p = parse("A - warsztat 15h\ndaty: 22.10\nsala 1\n\nB – warsztat 15h\ndaty: 15.10\nsala 2");
        assert_eq!(p.entries.len(), 2);
        assert_eq!(p.entries[1].name, "B");
        assert_eq!(p.entries[1].common.dates, [(15, 10)]);
    }

    #[test]
    fn reports_what_it_does_not_understand() {
        let e = one("X - wykład 5h\ndaty: 02.11\nzajęcia odwołane do odwołania\nw dniu 02.11 zajęcia w sali gimnastycznej");
        assert_eq!(e.unknown.len(), 2);
    }
}
