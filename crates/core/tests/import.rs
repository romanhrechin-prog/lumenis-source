//! Перевірка імпорту на таблиці, побудованій як справжній файл розкладу
//! (імена викладачів вигадані).

use chrono::NaiveDate;
use lumenis_core::schedule::{read, Course, Profile, Schedule};
use lumenis_core::store::{EventInput, ImportRequest, SemesterInput, Store, SubjectInput, Summary};
use std::path::{Path, PathBuf};

const WEB: &str = "technologie webowe i internet rzeczy|";

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/schedule.xlsx")
}

fn day(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day).unwrap()
}

fn profile(specialization: &str, english: &str) -> Profile {
    Profile {
        specialization: specialization.into(),
        subgroups: [("jezyk angielski".to_string(), english.to_string())].into(),
    }
}

fn load(specialization: &str, english: &str) -> Schedule {
    read(&fixture(), Some(&profile(specialization, english)), 2000).unwrap()
}

fn course<'a>(schedule: &'a Schedule, key: &str) -> &'a Course {
    schedule.courses.iter().find(|c| c.key == key).unwrap()
}

fn lessons(course: &Course) -> Vec<String> {
    course
        .lessons
        .iter()
        .map(|l| format!("{} {}-{}", l.date.format("%d.%m.%y"), l.start.format("%H:%M"), l.end.format("%H:%M")))
        .collect()
}

#[test]
fn finds_all_courses_of_the_specialization() {
    let s = load(WEB, "1");
    let found: Vec<_> = s.courses.iter().map(|c| (c.key.as_str(), c.lessons.len())).collect();
    assert_eq!(
        found,
        [
            ("jezyk angielski|language", 8),
            ("komunikacja miedzykulturowa|workshop", 3),
            ("podstawy teorii grafow|lecture", 5),
            ("programowanie|lecture", 7),
            ("programowanie|lab", 14),
            ("programowanie baz danych|lecture", 10),
            ("programowanie baz danych|lab", 10),
            ("programowanie w jezyku java|lecture", 10),
            ("programowanie w jezyku java|lab", 10),
            ("projektowanie graficznych interfejsow uzytkownika|lecture", 10),
            ("projektowanie graficznych interfejsow uzytkownika|lab", 10),
            ("rachunek prawdopodobienstwa i statystyka|lecture", 5),
            ("rachunek prawdopodobienstwa i statystyka|exercise", 6),
            ("techniki rozwoju kreatywnosci|workshop", 3),
            ("wprowadzenie do grafiki komputerowej|lab", 10),
            ("wstep do inzynierii oprogramowania|lecture", 5),
            ("wstep do inzynierii oprogramowania|lab", 11),
        ]
    );
    assert!(s.warnings.is_empty(), "{:?}", s.warnings);
}

/// Той самий тиждень, що й на макеті «Календар · Тиждень».
#[test]
fn reproduces_the_reference_week() {
    let s = load(WEB, "1");
    let mut week: Vec<String> = Vec::new();
    for c in &s.courses {
        for l in &c.lessons {
            if l.date >= day(2026, 11, 23) && l.date <= day(2026, 11, 29) {
                week.push(format!(
                    "{} {}-{} {} {}",
                    l.date.format("%d"),
                    l.start.format("%H:%M"),
                    l.end.format("%H:%M"),
                    c.key.split('|').next().unwrap(),
                    l.room.as_deref().unwrap_or("online"),
                ));
            }
        }
    }
    week.sort();
    assert_eq!(
        week,
        [
            "23 17:00-18:35 wstep do inzynierii oprogramowania 207",
            "23 18:45-21:15 programowanie 208",
            "24 09:05-12:30 programowanie baz danych 211",
            "24 12:35-15:05 programowanie w jezyku java 211",
            "25 14:20-16:00 programowanie w jezyku java online",
            "25 16:05-17:45 programowanie baz danych online",
            "25 17:50-19:30 projektowanie graficznych interfejsow uzytkownika online",
            "26 08:00-09:30 jezyk angielski 122",
            "26 10:50-15:05 techniki rozwoju kreatywnosci 122",
            "26 15:15-17:45 wprowadzenie do grafiki komputerowej 213",
            "26 17:50-20:20 projektowanie graficznych interfejsow uzytkownika 213",
            "27 10:50-12:30 podstawy teorii grafow online",
            "27 12:35-14:15 rachunek prawdopodobienstwa i statystyka online",
            "27 17:00-18:35 wstep do inzynierii oprogramowania online",
        ]
    );
}

#[test]
fn applies_exceptions() {
    let s = load(WEB, "1");
    // Одна й та сама лекція з двох клітинок: у першій час указано текстом.
    assert_eq!(
        lessons(course(&s, "programowanie|lecture")),
        [
            "02.10.26 18:45-21:15",
            "23.10.26 15:15-19:30",
            "06.11.26 15:15-19:30",
            "13.11.26 15:15-19:30",
            "20.11.26 18:45-21:15",
            "11.12.26 17:50-21:15",
            "08.01.27 15:15-19:30",
        ]
    );
    let lab = lessons(course(&s, "wstep do inzynierii oprogramowania|lab"));
    assert_eq!(lab[3], "26.10.26 16:05-18:35");
    assert_eq!(lab[4], "02.11.26 17:00-18:35");
    assert_eq!(lab[6], "10.11.26 15:15-20:20");
    let english = course(&s, "jezyk angielski|language");
    assert_eq!(lessons(english)[7], "10.12.26 08:00-08:45");
    let programming = course(&s, "programowanie|lab");
    assert_eq!(lessons(programming)[13], "18.01.27 17:50-18:35");
    assert_eq!(programming.lessons[13].usual_time.as_deref(), Some("18:45–21:15"));
}

#[test]
fn respects_subgroup_and_specialization() {
    let english = |s: &Schedule| {
        let l = &course(s, "jezyk angielski|language").lessons[0];
        (l.start.to_string(), l.room.clone().unwrap())
    };
    assert_eq!(english(&load(WEB, "1")), ("08:00:00".into(), "122".into()));
    assert_eq!(english(&load(WEB, "2")), ("08:50:00".into(), "224A".into()));

    let ai = load("sztuczna inteligencja|1", "1");
    assert!(ai.courses.iter().all(|c| !c.key.starts_with("programowanie baz")));
    assert!(ai.courses.iter().any(|c| c.key == "podstawy teorii grafow|lecture"));
    let shared = course(&ai, "techniki rozwoju kreatywnosci|workshop");
    assert_eq!(shared.shared_with, ["Technologie Webowe i Internet rzeczy"]);
}

#[test]
fn every_specialization_is_read_without_unknown_text() {
    let ids: Vec<String> = load(WEB, "1").specializations.into_iter().map(|s| s.id).collect();
    assert_eq!(ids.len(), 4);
    for id in ids {
        let s = load(&id, "1");
        for w in &s.warnings {
            // У файлі є дата, що справді не збігається з днем тижня.
            assert!(w.text.contains("не збігається з днем тижня"), "{id}: {w:?}");
        }
    }
}

// ---- Імпорт у базу ----

fn store() -> (Store, i64) {
    let mut store = Store::in_memory().unwrap();
    let id = store
        .create_semester(&SemesterInput {
            name: "Осінній семестр 2026".into(),
            program: "Informatyka".into(),
            start_date: day(2026, 10, 1),
            end_date: day(2027, 2, 15),
        })
        .unwrap();
    (store, id)
}

fn request() -> ImportRequest {
    ImportRequest { path: fixture(), profile: Some(profile(WEB, "1")), skipped: vec![] }
}

fn all(store: &Store, semester: i64) -> Vec<lumenis_core::store::Event> {
    store.events(semester, day(2026, 1, 1), day(2027, 12, 31)).unwrap()
}

fn as_input(e: &lumenis_core::store::Event) -> EventInput {
    EventInput {
        subject_id: e.subject_id,
        title: e.title.clone(),
        kind: e.kind.clone(),
        date: e.date,
        start: e.start.clone(),
        end: e.end.clone(),
        room: e.room.clone(),
        online: e.online,
        teacher: e.teacher.clone(),
        note: e.note.clone(),
    }
}

#[test]
fn second_import_changes_nothing() {
    let (mut store, id) = store();
    let first = store.apply_import(id, &request(), true).unwrap();
    assert_eq!(first, Summary { added: 137, ..Default::default() });
    assert_eq!(store.subjects(id).unwrap().len(), 17);

    let before: Vec<i64> = all(&store, id).iter().map(|e| e.id).collect();
    let second = store.apply_import(id, &request(), true).unwrap();
    assert_eq!(second, Summary { unchanged: 137, ..Default::default() });
    assert_eq!(all(&store, id).iter().map(|e| e.id).collect::<Vec<_>>(), before);
    assert_eq!(store.subjects(id).unwrap().len(), 17);
}

#[test]
fn preview_matches_result_and_writes_nothing() {
    let (mut store, id) = store();
    let preview = store.preview_import(id, &request()).unwrap();
    assert!(all(&store, id).is_empty());
    assert_eq!(preview.outside_semester, 0);
    assert!(preview.courses.iter().all(|c| !c.exists));
    assert_eq!(preview.summary, store.apply_import(id, &request(), true).unwrap());
    assert!(store.preview_import(id, &request()).unwrap().courses.iter().all(|c| c.exists));
}

#[test]
fn reimport_keeps_manual_work() {
    let (mut store, id) = store();
    store.apply_import(id, &request(), true).unwrap();
    let events = all(&store, id);

    let mut edited = as_input(&events[0]);
    edited.start = "7:30".into();
    edited.room = "999".into();
    edited.online = false;
    store.update_event(events[0].id, edited).unwrap();
    let mut own = as_input(&events[1]);
    own.title = "Моя подія".into();
    own.subject_id = None;
    let own = store.create_event(id, own).unwrap();
    store.delete_event(events[2].id).unwrap();

    let summary = store.apply_import(id, &request(), true).unwrap();
    assert_eq!(summary, Summary { added: 1, unchanged: 135, kept: 1, ..Default::default() });
    let after = all(&store, id);
    let edited = after.iter().find(|e| e.id == events[0].id).unwrap();
    assert_eq!((edited.start.as_str(), edited.room.as_str()), ("07:30", "999"));
    assert!(after.iter().any(|e| e.id == own && e.title == "Моя подія"));
}

#[test]
fn switching_subgroup_updates_instead_of_duplicating() {
    let (mut store, id) = store();
    store.apply_import(id, &request(), true).unwrap();
    let mut other = request();
    other.profile = Some(profile(WEB, "2"));
    // У gr.2 немає заняття 10.12, решта сім лише змінюють час, зал і викладача.
    let summary = store.apply_import(id, &other, true).unwrap();
    assert_eq!(summary, Summary { updated: 7, removed: 1, unchanged: 129, ..Default::default() });
    // Профіль запам'ятовується для наступного імпорту.
    let mut remembered = request();
    remembered.profile = None;
    assert_eq!(store.preview_import(id, &remembered).unwrap().profile, profile(WEB, "2"));
}

#[test]
fn skipped_courses_are_left_alone() {
    let (mut store, id) = store();
    let mut partial = request();
    partial.skipped = vec!["jezyk angielski|language".into()];
    assert_eq!(store.apply_import(id, &partial, true).unwrap().added, 129);
    assert_eq!(store.subjects(id).unwrap().len(), 16);
    store.apply_import(id, &request(), true).unwrap();
    assert_eq!(store.apply_import(id, &partial, true).unwrap().removed, 0);
    assert_eq!(all(&store, id).len(), 137);
}

#[test]
fn subject_created_later_adopts_its_lessons() {
    let (mut store, id) = store();
    store.apply_import(id, &request(), false).unwrap();
    assert!(store.subjects(id).unwrap().is_empty());
    let subject = SubjectInput {
        name: "Podstawy teorii grafów".into(),
        kind: "lecture".into(),
        teacher: String::new(),
        color: None,
        url: String::new(),
        meeting_url: String::new(),
        pinned: false,
    };
    store.create_subject(id, &subject).unwrap();
    assert_eq!(store.subjects(id).unwrap()[0].event_count, 5);
    assert!(store.create_subject(id, &subject).is_err());
}

#[test]
fn lecture_and_lab_share_a_color() {
    let (mut store, id) = store();
    store.apply_import(id, &request(), true).unwrap();
    let subjects = store.subjects(id).unwrap();
    let colors = |name: &str| -> Vec<i64> {
        subjects.iter().filter(|s| s.name == name).map(|s| s.color).collect()
    };
    let java = colors("Programowanie w języku JAVA");
    assert_eq!(java[0], java[1]);
    let distinct: std::collections::HashSet<_> = subjects.iter().map(|s| s.color).collect();
    assert_eq!(distinct.len(), 11);
}

#[test]
fn semesters_are_separate_and_survive_reopening() {
    let path = std::env::temp_dir().join(format!("lumenis-test-{}/lumenis.db", std::process::id()));
    let (winter, summer);
    {
        let mut store = Store::open(&path).unwrap();
        let input = |name: &str, from, to| SemesterInput {
            name: name.into(),
            program: String::new(),
            start_date: from,
            end_date: to,
        };
        winter = store.create_semester(&input("Осінь", day(2026, 10, 1), day(2027, 2, 15))).unwrap();
        store.apply_import(winter, &request(), true).unwrap();
        summer = store.create_semester(&input("Літо", day(2027, 2, 20), day(2027, 6, 30))).unwrap();
        assert!(all(&store, summer).is_empty());
        assert!(store.create_semester(&input("Х", day(2027, 2, 2), day(2027, 2, 1))).is_err());
        store.activate_semester(winter).unwrap();
    }
    let mut store = Store::open(&path).unwrap();
    let semesters = store.semesters().unwrap();
    assert_eq!(semesters.iter().find(|s| s.active).unwrap().id, winter);
    assert_eq!(all(&store, winter).len(), 137);
    store.delete_semester(winter).unwrap();
    assert!(all(&store, winter).is_empty());
    assert_eq!(store.semesters().unwrap()[0].id, summer);
    assert!(store.semesters().unwrap()[0].active);
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn rejects_files_that_are_not_a_schedule() {
    let path = std::env::temp_dir().join(format!("lumenis-bad-{}.xlsx", std::process::id()));
    std::fs::write(&path, "not a zip").unwrap();
    assert!(read(&path, None, 2026).is_err());
    std::fs::remove_file(&path).unwrap();
}
