//! Назви розділів і завдань на платформі: викладачі пишуть їх по-різному,
//! з номерами, датами й годинами впереміш.

use crate::text::{collapse, fold};
use chrono::NaiveDate;
use regex::Regex;
use std::sync::LazyLock;

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("правильний вираз")
}

/// Назва без номера спереду й дати в кінці: «1. Tablice» → «Tablice»,
/// «Wykład 2 (23.10.2026) ST» → «Wykład 2».
pub fn clean(name: &str) -> String {
    static NUMBER: LazyLock<Regex> = LazyLock::new(|| regex(r"^(\d{1,2}\s*[.)]|0\d)\s*"));
    static DATE: LazyLock<Regex> = LazyLock::new(|| {
        regex(r"(?i)[\s(–-]*\b\d{1,2}(\.\d{1,2}\.\d{4,5}|\s+(stycz|lut|mar|kwie|maj|czerw|lip|sierp|wrze|pa[źz]dz|listop|grud)\p{L}*)\b.*$")
    });
    let name = collapse(name);
    // Спершу дата: у «2.10.2026» день схожий на номер.
    let short = DATE.replace(&name, "");
    let short = NUMBER.replace(&short, "");
    let short = short.trim().trim_end_matches(['.', ':', '-', '–']).trim_end();
    if short.is_empty() { name } else { short.to_string() }
}

/// Дата, записана в назві цілком: «Wykład 1 - 2.10.2026».
pub fn date(name: &str) -> Option<NaiveDate> {
    static DATE: LazyLock<Regex> = LazyLock::new(|| regex(r"\b(\d{1,2})\.(\d{1,2})\.0?(\d{4})\d?\b"));
    let found = DATE.captures(name)?;
    let part = |i: usize| found[i].parse::<u32>().ok();
    NaiveDate::from_ymd_opt(part(3)? as i32, part(2)?, part(1)?)
}

/// Розділ зібрано за видом матеріалів, а не за заняттями: «Zadania», «Materiały», «Rozwiązania».
pub fn is_shelf(name: &str) -> bool {
    matches!(
        fold(name).as_str(),
        "zadania" | "materialy" | "materialy dodatkowe" | "rozwiazania" | "zaliczenie" | "pliki" | "cwiczenia"
            | "laboratoria" | "wyklady" | "prezentacje" | "literatura" | "sylabus" | "assignments" | "materials"
            | "solutions" | "files" | "exercises" | "lectures" | "завдання" | "матеріали" | "розв язки" | "файли"
    )
}

/// Назва нічого не каже про зміст: «Temat 9», «Zajęcia 1», «Lab 8».
pub fn is_placeholder(title: &str) -> bool {
    static PLAIN: LazyLock<Regex> = LazyLock::new(|| {
        regex(r"^(temat|topic|zajecia|zadanie|wyklad|lab|laboratorium|cwiczenia|week|section|тема|заняття) ?\d{1,2}$")
    });
    PLAIN.is_match(&fold(title))
}

/// Скринька для робіт без власної назви.
pub fn is_plain_box(name: &str) -> bool {
    let name = fold(name);
    name.contains("skrzynka") || name.starts_with("tu wrzuc") || is_placeholder(&name)
}

pub fn is_exam(name: &str) -> bool {
    let name = fold(name);
    name.starts_with("egzamin") || name.starts_with("exam") || name.contains("termin zaliczenia")
}

/// Номер заняття в назві елемента: «Lab 5», «Programowanie L4», «Wykład 2».
pub fn lesson_number(name: &str) -> Option<i64> {
    static NUMBER: LazyLock<Regex> = LazyLock::new(|| {
        regex(r"\b(?:lab|laboratorium|laboratoria|l|wyklad|w|cwiczenia|cwiczenie|zajecia|temat|topic|lista|zestaw|lecture) ?0?(\d{1,2})\b")
    });
    NUMBER.captures(&fold(name))?[1].parse().ok().filter(|n| *n > 0)
}

/// Файл із завданням, а не матеріал для читання.
pub fn is_exercise(name: &str) -> bool {
    static WORDS: LazyLock<Regex> =
        LazyLock::new(|| regex(r"cwicz|zadani|\blab ?\d|\blaborator|\bzestaw|\bexercise|\btask|\bassignment|завдан|вправ"));
    WORDS.is_match(&fold(name))
}

/// Ім'я файлу без розширення.
pub fn stem(name: &str) -> &str {
    match name.rfind('.') {
        Some(dot) if dot > 0 => &name[..dot],
        _ => name,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_lose_numbers_and_dates() {
        for (name, title) in [
            ("1. Wstęp do programowania", "Wstęp do programowania"),
            ("5.Listy", "Listy"),
            ("01 Organizacja pracy.", "Organizacja pracy"),
            ("02. Audyt UI/UX (Definiowanie problemu)", "Audyt UI/UX (Definiowanie problemu)"),
            ("Funkcje i procedury 13 październik godz. 16:05", "Funkcje i procedury"),
            ("Wykład 1 - 2.10.2026", "Wykład 1"),
            ("Wykład 3 (20.11.2026) ST + PUW", "Wykład 3"),
            ("Tabele - stream()", "Tabele - stream()"),
            ("3D modelowanie", "3D modelowanie"),
            ("2.10.2026", "2.10.2026"),
            ("Lab 7  PL/SQL", "Lab 7 PL/SQL"),
        ] {
            assert_eq!(clean(name), title);
        }
        assert_eq!(date("Wykład 1 - 2.10.2026"), NaiveDate::from_ymd_opt(2026, 10, 2));
        assert_eq!(date("Wykład (23.10.02026 r.)"), NaiveDate::from_ymd_opt(2026, 10, 23));
        assert_eq!(date("Wykład 1 - 32.10.2026"), None);
    }

    #[test]
    fn names_tell_lessons_and_exercises() {
        for (name, number) in
            [("Lab1", 1), ("Lab 10", 10), ("Programowanie L4.pdf", 4), ("Wykład 2", 2), ("Laboratorium 03", 3)]
        {
            assert_eq!(lesson_number(name), Some(number), "{name}");
        }
        assert_eq!(lesson_number("Figury.h"), None);
        assert_eq!(lesson_number("Egzamin 2026"), None);
        assert!(is_exercise("Ćwiczenia 1 do 10") && is_exercise("Lab1.pdf") && is_exercise("Miary - zadania.pdf"));
        assert!(!is_exercise("2_1_Warstwy.pdf") && !is_exercise("zasady_budowania_UI.pdf"));
        assert!(is_placeholder("Zajecia 2") && !is_placeholder("Lab 2 Funkcje"));
        assert!(is_plain_box("Skrzynka odbiorcza ") && !is_plain_box("Projekt na wybrany temat"));
        assert!(is_shelf("Rozwiązania") && !is_shelf("Projekt zaliczeniowy"));
    }
}
