//! Синхронізація з навчальною платформою на Moodle (для WSPA це PUW).
//!
//! * [`client`] входить на платформу й читає курси, завдання та файли.
//! * [`plan`] порівнює курс із предметом у Lumenis і складає список змін.
//! * [`rooms`] вибирає кімнату для кожного онлайн-заняття, [`marks`] читає оцінки.
//! * [`sync`] описує, у якому порядку це відбувається.
//!
//! Записує зміни в базу `store::moodle`. На платформу Lumenis нічого не надсилає.

pub mod client;
pub mod marks;
pub mod plan;
pub mod rooms;
pub mod sync;
mod titles;

use crate::schedule::Specialization;
use crate::text::{fold, words};
use chrono::{NaiveDate, NaiveDateTime};
use regex::Regex;
use serde::Serialize;
use std::sync::LazyLock;

pub use client::{Account, Client, Fault};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CourseInfo {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct Course {
    pub id: i64,
    pub sections: Vec<Section>,
    /// Оцінки користувача в цьому курсі.
    pub grades: Vec<marks::RemoteGrade>,
}

#[derive(Debug, Clone)]
pub struct Section {
    pub id: i64,
    pub number: i64,
    pub name: String,
    pub modules: Vec<Module>,
}

#[derive(Debug, Clone, Default)]
pub struct Module {
    pub id: i64,
    /// Тип елемента в Moodle: `resource`, `folder`, `assign`, `bigbluebuttonbn`…
    pub kind: String,
    pub name: String,
    /// Сторінка елемента на платформі.
    pub url: Option<String>,
    /// Куди веде елемент-посилання.
    pub target: Option<String>,
    pub files: Vec<RemoteFile>,
    pub assignment: Option<Assignment>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RemoteFile {
    pub name: String,
    pub size: i64,
    /// Остання зміна, секунди Unix.
    pub changed: i64,
    pub url: String,
}

#[derive(Debug, Clone, Default)]
pub struct Assignment {
    pub id: i64,
    pub text: String,
    /// Умова, прикріплена до самого завдання.
    pub files: Vec<RemoteFile>,
    pub due: Option<NaiveDateTime>,
    /// Після цього моменту платформа роботу вже не прийме.
    pub closes: Option<NaiveDateTime>,
    /// Коли роботу здано.
    pub sent: Option<NaiveDate>,
    pub sent_files: Vec<String>,
}

/// Слова, якими в назві курсу позначають тип занять.
fn kind_words(kind: &str) -> &'static [&'static str] {
    match kind {
        "lecture" => &["wyklad", "lecture", "лекція"],
        "lab" => &["laborator", "lab", "лаборатор"],
        "exercise" => &["cwiczeni", "exercise", "вправи"],
        "workshop" => &["warsztat", "workshop", "воркшоп"],
        "language" => &["lektorat", "language", "лекторат"],
        _ => &[],
    }
}

/// Курс платформи для предмета. Назви там довші: «INF ST sem. 3 - Programowanie - laboratorium 26/27»,
/// тому назва предмета має збігтися з цілою частиною між тире.
pub fn guess_course(name: &str, kind: &str, courses: &[CourseInfo]) -> Option<i64> {
    let wanted = fold(name);
    courses
        .iter()
        .filter(|c| {
            let parts: Vec<String> =
                c.name.replace(['–', '—'], "-").split(" - ").map(fold).collect();
            let Some(at) = parts.iter().position(|p| *p == wanted) else { return false };
            let kinds = kind_words(kind);
            kinds.is_empty()
                || parts[at + 1..]
                    .iter()
                    .flat_map(|p| words(p))
                    .any(|w| kinds.iter().any(|k| w.starts_with(k)))
        })
        // Той самий предмет торік має менший номер курсу.
        .map(|c| c.id)
        .max()
}

/// Спеціалізація з файлу розкладу, на яку вказують назви курсів: «… - laboratorium Sp.: TW 26/27».
/// Скорочення складене з перших літер назви. `None`, якщо підходить не рівно одна.
pub fn guess_specialization<'a>(options: &'a [Specialization], courses: &[CourseInfo]) -> Option<&'a str> {
    static SHORT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bSp\.?:\s*(\p{Lu}{2,})\b").unwrap());
    let mut fitting = Vec::new();
    for course in courses {
        let Some(short) = SHORT.captures(&course.name).map(|c| c[1].to_lowercase()) else { continue };
        for option in options {
            let initials: String = words(&fold(&option.label)).iter().filter_map(|w| w.chars().next()).collect();
            if initials.starts_with(&fold(&short)) && !fitting.contains(&option.id.as_str()) {
                fitting.push(&option.id);
            }
        }
    }
    if let [only] = fitting[..] { Some(only) } else { None }
}

/// Файли .xlsx, схожі на розклад: лежать у розділі чи папці з «plan» у назві.
pub fn schedule_files(course: &Course) -> Vec<RemoteFile> {
    let about = |name: &str| {
        words(name).iter().any(|w| ["plan", "rozklad", "schedule", "timetable", "розклад"].iter().any(|k| w.starts_with(k)))
    };
    course
        .sections
        .iter()
        .flat_map(|s| s.modules.iter().map(move |m| (s, m)))
        .flat_map(|(s, m)| m.files.iter().map(move |f| (s, m, f)))
        .filter(|(s, m, f)| {
            f.name.to_lowercase().ends_with(".xlsx") && (about(&s.name) || about(&m.name) || about(&f.name))
        })
        .map(|(_, _, f)| f.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_specialization_is_guessed_only_when_it_is_clear() {
        let options: Vec<Specialization> = [
            ("tw", "Technologie Webowe i Internet rzeczy"),
            ("si1", "Sztuczna inteligencja gr.1"),
            ("si2", "Sztuczna inteligencja gr.2"),
        ]
        .map(|(id, label)| Specialization { id: id.into(), label: label.into() })
        .into();
        let courses = |name: &str| [CourseInfo { id: 1, name: name.into() }, CourseInfo { id: 2, name: "Fizyka".into() }];
        let guess = |name: &str| guess_specialization(&options, &courses(name)).map(String::from);
        assert_eq!(guess("INF ST sem. 3 - Java - laboratorium Sp.: TW 26/27").as_deref(), Some("tw"));
        assert_eq!(guess("INF ST sem. 3 - Python - wykład Sp.: SI 26/27"), None);
        assert_eq!(guess("INF ST sem. 3 - Java - wykład 26/27"), None);
    }

    #[test]
    fn finds_the_course_of_a_subject() {
        let courses: Vec<CourseInfo> = [
            (1, "INF ST sem. 3 - Programowanie baz danych - laboratorium Sp.: TW 26/27"),
            (2, "INF ST sem. 3 - Programowanie - laboratorium  26/27"),
            (3, "INF ST, PUW sem.3 - Programowanie - wykład 26/27"),
            (4, "INF ST sem. 3 - Techniki rozwoju kreatywności – warsztat 26/27"),
            (5, "Język angielski - wybór poziomu - studia stacjonarne 25/26 - INF"),
            (6, "INF ST sem. 1-4 - Język angielski - lektorat 25/26 - grupa 1"),
            (7, "INF ST sem. 3 - Programowanie - laboratorium  27/28"),
        ]
        .map(|(id, name)| CourseInfo { id, name: name.into() })
        .into();
        let guess = |name, kind| guess_course(name, kind, &courses);
        assert_eq!(guess("Programowanie", "lab"), Some(7));
        assert_eq!(guess("Programowanie", "lecture"), Some(3));
        assert_eq!(guess("Programowanie", "exercise"), None);
        assert_eq!(guess("Programowanie baz danych", "lab"), Some(1));
        assert_eq!(guess("Techniki rozwoju kreatywnosci", "workshop"), Some(4));
        assert_eq!(guess("Język angielski", "language"), Some(6));
        assert_eq!(guess("Fizyka", "lab"), None);
    }
}
