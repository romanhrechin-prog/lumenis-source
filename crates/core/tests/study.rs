//! Теми, сторінки .md, файли, завдання, оцінки й нагадування.

use chrono::{Duration, Local, NaiveDate, NaiveDateTime};
use lumenis_core::store::{
    inspect, remind_at, save_copy, unpack, About, Moment, Phase, Timer, GradeInput, HitKind, NoteInput, Role, SemesterInput, Source, Status, Store, Study, SubjectInput,
    SubtaskInput, TaskInput, TopicInput, Unit,
};
use std::path::{Path, PathBuf};
use std::time::{Duration as Clock, Instant};

struct Sandbox {
    dir: PathBuf,
    store: Store,
    semester: i64,
    subject: i64,
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn day(month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, month, day).unwrap()
}

fn subject(name: &str, kind: &str) -> SubjectInput {
    SubjectInput {
        name: name.into(),
        kind: kind.into(),
        teacher: String::new(),
        color: None,
        url: String::new(),
        meeting_url: String::new(),
        pinned: false,
    }
}

fn topic(title: &str) -> TopicInput {
    TopicInput { number: None, title: title.into(), date: Some(day(10, 22)) }
}

fn task(title: &str, topic_id: Option<i64>, due_date: Option<NaiveDate>) -> TaskInput {
    TaskInput {
        topic_id,
        title: title.into(),
        description: String::new(),
        due_date,
        due_time: None,
        status: Status::Todo,
        priority: 1,
        remind_hours: None,
        subtasks: vec![],
    }
}

fn sandbox(name: &str) -> Sandbox {
    let dir = std::env::temp_dir().join(format!("lumenis-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut store = Store::open(&dir.join("lumenis.db")).unwrap();
    let semester = store
        .create_semester(&SemesterInput {
            name: "Осінь 2026".into(),
            program: String::new(),
            start_date: day(10, 1),
            end_date: day(12, 31),
        })
        .unwrap();
    let subject = store.create_subject(semester, &subject("Grafika 2D/3D", "lab")).unwrap();
    Sandbox { dir, store, semester, subject }
}

impl Sandbox {
    fn source(&self, name: &str, text: &str) -> PathBuf {
        let dir = self.dir.join("джерело");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(name), text).unwrap();
        dir.join(name)
    }

    fn trash(&self) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(self.dir.join("Видалене")) else { return vec![] };
        entries.map(|e| e.unwrap().file_name().into_string().unwrap()).collect()
    }
}

fn read(path: impl AsRef<Path>) -> String {
    std::fs::read_to_string(path).unwrap()
}

#[test]
fn topic_gets_a_folder_with_a_page_from_the_template() {
    let mut s = sandbox("create");
    let first = s.store.create_topic(s.subject, &topic("Zaznaczenia i maski")).unwrap();
    let second = s.store.create_topic(s.subject, &topic("Ścieżki: obiekty?")).unwrap();
    let dir = s.dir.join("Осінь 2026/Grafika 2D 3D - лабораторна");
    assert_eq!(s.store.topic_dir(first).unwrap(), dir.join("01 Zaznaczenia i maski"));
    assert_eq!(s.store.topic_dir(second).unwrap(), dir.join("02 Ścieżki obiekty"));
    let file = read(dir.join("01 Zaznaczenia i maski/01 Zaznaczenia i maski.md"));
    assert!(file.starts_with("# Zaznaczenia i maski\n\n## Мета теми\n"));
    assert!(file.contains("## Матеріали") && file.contains("## Виконане завдання"));

    s.store.save_template("## Моє\n").unwrap();
    let third = s.store.create_topic(s.subject, &topic("Blender")).unwrap();
    let text = s.store.page(third).unwrap();
    assert_eq!(text, "## Моє\n\n## Матеріали\n\n## Виконане завдання\n\n");
    s.store.save_template("  ").unwrap();
    assert!(s.store.template().unwrap().contains("## Конспект"));
    assert!(s.store.create_topic(s.subject, &topic("  ")).is_err());
}

#[test]
fn renaming_moves_the_folder_and_keeps_the_text() {
    let mut s = sandbox("rename");
    let id = s.store.create_topic(s.subject, &topic("Stara")).unwrap();
    let source = s.source("a.pdf", "pdf");
    s.store.add_files(id, Role::Material, None, &[source]).unwrap();
    let base = s.store.page(id).unwrap();
    let base = s.store.save_page(id, "конспект", &base).unwrap().text;

    let input = TopicInput { number: Some(4), title: "Nowa".into(), date: None };
    s.store.update_topic(id, &input).unwrap();
    let dir = s.store.topic_dir(id).unwrap();
    assert!(dir.ends_with("04 Nowa"));
    assert!(read(dir.join("04 Nowa.md")).starts_with("# Nowa\n\nконспект"));
    assert!(!dir.with_file_name("01 Stara").exists());
    assert!(!s.store.topic_files(id).unwrap()[0].missing);
    // Відкрита сторінка й далі зберігається: змінилася лише назва.
    assert!(!s.store.save_page(id, "далі", &base).unwrap().replaced);
    // Дата без нової назви папку не чіпає.
    s.store.update_topic(id, &TopicInput { date: Some(day(11, 5)), ..input }).unwrap();
    assert_eq!(s.store.topic_dir(id).unwrap(), dir);
    // Нова тема продовжує нумерацію.
    let next = s.store.create_topic(s.subject, &topic("Dalej")).unwrap();
    assert_eq!(s.store.topics(s.subject).unwrap().last().unwrap().number, 5);
    assert!(s.store.topic_dir(next).unwrap().ends_with("05 Dalej"));
}

#[test]
fn changes_from_another_program_are_kept_aside() {
    let mut s = sandbox("conflict");
    let id = s.store.create_topic(s.subject, &topic("Тема")).unwrap();
    let base = s.store.page(id).unwrap();
    let path = s.store.topic_dir(id).unwrap().join("01 Тема.md");
    std::fs::write(&path, "# Тема\n\nз Obsidian").unwrap();

    let first = s.store.save_page(id, "моє", &base).unwrap();
    assert!(first.replaced);
    assert_eq!(s.store.page(id).unwrap(), first.text);
    assert!(read(s.dir.join("Видалене").join(&s.trash()[0])).contains("з Obsidian"));
    assert!(!s.store.save_page(id, "моє 2", &first.text).unwrap().replaced);
    assert_eq!(s.trash().len(), 1);
}

#[test]
fn files_are_copied_and_deleted_ones_can_be_recovered() {
    let mut s = sandbox("files");
    let id = s.store.create_topic(s.subject, &topic("Тема")).unwrap();
    let work = s.store.create_task(s.subject, &task("Колаж", Some(id), None)).unwrap();
    let source = s.source("kolaż.jpg", "фото");
    s.store.add_files(id, Role::Work, Some(work), &[source.clone(), source.clone()]).unwrap();
    s.store.add_link(id, "docs.blender.org/", "").unwrap();
    assert!(s.store.add_link(id, "file:///etc/passwd", "").is_err());
    assert!(s.store.add_files(id, Role::Work, None, &[s.dir.clone()]).is_err());

    let files = s.store.topic_files(id).unwrap();
    let names: Vec<_> = files.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["kolaż.jpg", "kolaż (2).jpg", "docs.blender.org"]);
    assert_eq!((files[0].task_id, files[0].size), (Some(work), 8));
    assert_eq!(files[2].url.as_deref(), Some("https://docs.blender.org/"));
    assert_eq!(s.store.file_path(files[2].id).unwrap(), None);
    let copy = s.store.file_path(files[0].id).unwrap().unwrap();
    assert_eq!(read(&copy), "фото");

    s.store.delete_file(files[0].id).unwrap();
    assert!(!copy.exists() && source.exists());
    assert_eq!(s.trash().len(), 1);
    // Видалене завдання лишає роботу в темі.
    s.store.delete_task(work).unwrap();
    assert_eq!(s.store.topic_files(id).unwrap()[0].task_id, None);
    let found = &s.store.topics(s.subject).unwrap()[0];
    assert_eq!((found.materials, found.works), (1, 1));
}

#[test]
fn deleting_a_topic_keeps_its_tasks() {
    let mut s = sandbox("delete");
    let id = s.store.create_topic(s.subject, &topic("Тема")).unwrap();
    s.store.create_task(s.subject, &task("Завдання", Some(id), None)).unwrap();
    s.store.delete_topic(id).unwrap();
    assert_eq!(s.store.tasks(s.semester).unwrap()[0].topic_id, None);
    assert!(s.trash()[0].ends_with("01 Тема"));

    s.store.create_topic(s.subject, &topic("Ще")).unwrap();
    s.store.delete_subject(s.subject).unwrap();
    assert!(s.store.tasks(s.semester).unwrap().is_empty());
    assert_eq!(s.trash().len(), 2);
    assert!(!s.dir.join("Осінь 2026").exists());
}

#[test]
fn tasks_are_ordered_by_deadline() {
    let mut s = sandbox("tasks");
    let mut add = |title: &str, due: Option<NaiveDate>, time: Option<&str>| {
        let input = TaskInput { due_time: time.map(Into::into), ..task(title, None, due) };
        s.store.create_task(s.subject, &input).unwrap()
    };
    add("без терміну", None, None);
    add("увечері", Some(day(12, 7)), None);
    add("зранку", Some(day(12, 7)), Some("8:05"));
    let first = add("раніше", Some(day(12, 1)), None);
    s.store.set_task_done(first, true).unwrap();

    let tasks = s.store.tasks(s.semester).unwrap();
    let titles: Vec<_> = tasks.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(titles, ["зранку", "увечері", "без терміну", "раніше"]);
    assert_eq!(tasks[0].due_time.as_deref(), Some("08:05"));
    assert!(tasks[3].status == Status::Done && tasks[3].completed_on.is_some());
    s.store.set_task_done(first, false).unwrap();
    assert!(s.store.tasks(s.semester).unwrap().iter().all(|t| t.completed_on.is_none()));
}

#[test]
fn wrong_tasks_are_rejected() {
    let mut s = sandbox("wrong");
    let other = s.store.create_subject(s.semester, &subject("Java", "lab")).unwrap();
    let foreign = s.store.create_topic(other, &topic("Класи")).unwrap();
    assert!(s.store.create_task(s.subject, &task("x", Some(foreign), None)).is_err());
    assert!(s.store.create_task(s.subject, &task(" ", None, None)).is_err());
    let timed = TaskInput { due_time: Some("10:00".into()), ..task("x", None, None) };
    assert!(s.store.create_task(s.subject, &timed).is_err());
    assert!(s.store.tasks(s.semester).unwrap().is_empty());
}

fn note(title: &str, subject_id: Option<i64>, tags: &[&str]) -> NoteInput {
    NoteInput {
        title: title.into(),
        subject_id,
        tags: tags.iter().map(|t| t.to_string()).collect(),
    }
}

#[test]
fn task_keeps_the_files_it_was_given_with() {
    let mut s = sandbox("task-files");
    let topic = s.store.create_topic(s.subject, &topic("Тема")).unwrap();
    let first = s.store.create_task(s.subject, &task("Лаб 4: UI", Some(topic), None)).unwrap();
    let second = s.store.create_task(s.subject, &task("Лаб 4: UI", None, None)).unwrap();
    let source = s.source("умова.pdf", "умова");
    s.store.add_task_files(first, &[source.clone(), source.clone()]).unwrap();
    s.store.add_task_files(second, &[source.clone()]).unwrap();
    s.store.add_task_link(first, "kurs.edu.pl/zad4", "Умова").unwrap();
    assert!(s.store.add_task_link(first, "file:///etc/passwd", "").is_err());
    assert!(s.store.add_task_files(first, &[s.dir.clone()]).is_err());

    // Умова не залежить від теми, і завдання з однаковою назвою не змішуються.
    s.store.delete_topic(topic).unwrap();
    let dir = s.dir.join("Осінь 2026/Grafika 2D 3D - лабораторна/Завдання");
    assert_eq!(read(dir.join("Лаб 4 UI/умова (2).pdf")), "умова");
    assert_eq!(read(dir.join("Лаб 4 UI (2)/умова.pdf")), "умова");
    let files = |s: &Sandbox, id| {
        let tasks = s.store.tasks(s.semester).unwrap();
        tasks.into_iter().find(|t| t.id == id).unwrap().files
    };
    let found = files(&s, first);
    let names: Vec<_> = found.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["умова.pdf", "умова (2).pdf", "Умова"]);
    assert_eq!(found[2].url.as_deref(), Some("https://kurs.edu.pl/zad4"));
    assert_eq!(s.store.task_file_path(found[2].id).unwrap(), None);
    assert!(found.iter().all(|f| !f.missing));

    s.store.delete_task_file(found[0].id).unwrap();
    std::fs::remove_file(dir.join("Лаб 4 UI/умова (2).pdf")).unwrap();
    let left = files(&s, first);
    assert_eq!(left.iter().map(|f| f.missing).collect::<Vec<_>>(), [true, false]);
    s.store.delete_task(first).unwrap();
    assert!(!dir.join("Лаб 4 UI").exists() && source.exists());
    assert_eq!(files(&s, second).len(), 1);
    assert_eq!(s.trash().len(), 3);
}

#[test]
fn notes_live_in_files_and_follow_their_subject() {
    let mut s = sandbox("notes");
    let id = s.store.create_note(s.semester, &note("Алгоритм A*", None, &["#графи"]), "\nтекст").unwrap();
    let path = s.dir.join("Осінь 2026/Нотатки/Алгоритм A.md");
    assert_eq!(read(&path), "---\ntags: [графи]\n---\n# Алгоритм A*\n\nтекст");
    // Розділи шаблону теми в нотатку не додаються.
    assert_eq!(s.store.note_text(id).unwrap(), "текст");

    let saved = s.store.save_note(id, "\n## Ідея\nДейкстра", "текст").unwrap();
    assert_eq!((saved.text.as_str(), saved.replaced), ("## Ідея\nДейкстра", false));
    s.store.update_note(id, &note("Алгоритм A*", Some(s.subject), &["графи", "іспит"])).unwrap();
    assert!(!path.exists());
    let moved = s.dir.join("Осінь 2026/Grafika 2D 3D - лабораторна/Нотатки/Алгоритм A.md");
    assert!(read(&moved).starts_with("---\ntags: [графи, іспит]\n---\n# Алгоритм A*\n\n## Ідея"));
    let found = &s.store.notes("").unwrap()[0];
    assert_eq!((found.file.as_str(), found.excerpt.as_str()), ("Алгоритм A", "Дейкстра"));
    assert_eq!(found.subject.as_deref(), Some("Grafika 2D/3D"));

    std::fs::write(&moved, "# Алгоритм A*\n\nз Obsidian").unwrap();
    assert!(s.store.save_note(id, "моє", &saved.text).unwrap().replaced);
    assert_eq!(s.trash().len(), 1);

    let other = s.store.create_subject(s.semester, &subject("Java", "lab")).unwrap();
    let same = s.store.create_note(s.semester, &note("Алгоритм A*", Some(s.subject), &[]), "").unwrap();
    assert!(moved.with_file_name("Алгоритм A (2).md").exists());
    s.store.update_note(same, &note("Алгоритм A*", Some(other), &[])).unwrap();
    s.store.delete_note(same).unwrap();
    s.store.create_note(s.semester, &note("Вільна", None, &[]), "").unwrap();
    s.store.delete_semester(s.semester).unwrap();
    assert!(s.store.notes("").unwrap().is_empty());
    assert!(!s.dir.join("Осінь 2026").exists());
    assert!(s.trash().iter().any(|n| n.ends_with("Вільна.md")));
}

#[test]
fn renaming_a_page_updates_links_to_it() {
    let mut s = sandbox("links");
    let target = s.store.create_note(s.semester, &note("Графи", None, &[]), "сам [[Графи]]").unwrap();
    let source = s
        .store
        .create_note(s.semester, &note("Джерело", None, &[]), "[[графи]] [[Графи|див.]] [[Графи та дерева]] ![[Графи.png]]")
        .unwrap();
    let topic_id = s.store.create_topic(s.subject, &topic("Blender")).unwrap();
    let base = s.store.page(topic_id).unwrap();
    s.store.save_page(topic_id, &format!("[[Графи#Вступ]]\n{base}"), &base).unwrap();

    s.store.update_note(target, &note("Теорія $1", None, &[])).unwrap();
    assert_eq!(
        s.store.note_text(source).unwrap(),
        "[[Теорія $1]] [[Теорія $1|див.]] [[Графи та дерева]] ![[Графи.png]]"
    );
    assert!(s.store.page(topic_id).unwrap().starts_with("[[Теорія $1#Вступ]]"));

    s.store.save_note(source, "[[01 Blender]]", &s.store.note_text(source).unwrap()).unwrap();
    s.store
        .update_topic(topic_id, &TopicInput { number: Some(2), title: "Nody".into(), date: None })
        .unwrap();
    assert_eq!(s.store.note_text(source).unwrap(), "[[02 Nody]]");
    let names: Vec<_> = s.store.link_targets().unwrap().into_iter().map(|t| t.file).collect();
    assert_eq!(names, ["02 Nody", "Джерело", "Теорія $1"]);
}

#[test]
fn attachments_get_names_that_can_be_linked() {
    let s = sandbox("attach");
    let source = s.source("знімок [1] #2.png", "png");
    let names = s.store.attach(&[source.clone(), source]).unwrap();
    assert_eq!(names, ["знімок 1 2.png", "знімок 1 2 (2).png"]);
    assert_eq!(read(s.store.attachment_path(&names[0]).unwrap()), "png");
    assert!(s.store.attachment_path("../lumenis.db").is_err());
}

#[test]
fn search_finds_everything_by_words() {
    let mut s = sandbox("search");
    let topic = s.store.create_topic(s.subject, &topic("Zaznaczenia i maski")).unwrap();
    let base = s.store.page(topic).unwrap();
    s.store.save_page(topic, &format!("## Конспект\nмаска ховає шар\n{base}"), &base).unwrap();
    let id = s.store.create_task(s.subject, &task("Колаж", Some(topic), Some(day(12, 7)))).unwrap();
    let file = s.source("Zadanie łódź.pdf", "");
    s.store.add_task_files(id, &[file]).unwrap();
    s.store.create_note(s.semester, &note("Шари", None, &["повторення"]), "Про **шар** і його маску").unwrap();

    let kinds = |s: &Sandbox, query: &str| -> Vec<HitKind> {
        s.store.search(query).unwrap().iter().map(|h| h.kind).collect()
    };
    assert_eq!(kinds(&s, "grafika"), [HitKind::Subject]);
    assert_eq!(kinds(&s, "MASKI zaznacz"), [HitKind::Topic]);
    assert_eq!(kinds(&s, "lodz"), [HitKind::Task]);
    assert_eq!(kinds(&s, "шар мас"), [HitKind::Topic, HitKind::Note]);
    assert_eq!(s.store.search("шар мас").unwrap()[1].excerpt, "Про шар і його маску");
    assert_eq!(kinds(&s, "#повтор"), [HitKind::Note]);
    assert!(kinds(&s, " ?! ").is_empty() && kinds(&s, "немає").is_empty());
}

#[test]
fn data_folder_can_be_copied_elsewhere() {
    let mut s = sandbox("relocate");
    let id = s.store.create_note(s.semester, &note("Графи", None, &[]), "текст").unwrap();
    let target = s.dir.with_extension("нова");
    let _ = std::fs::remove_dir_all(&target);
    std::fs::create_dir_all(&target).unwrap();
    assert!(s.store.relocate(&s.dir.join("Осінь 2026")).is_err());
    assert!(s.store.relocate(&s.dir).is_err());
    std::fs::write(target.join("чуже.txt"), "x").unwrap();
    assert!(s.store.relocate(&target).is_err());
    std::fs::remove_file(target.join("чуже.txt")).unwrap();

    s.store.relocate(&target).unwrap();
    let moved = Store::open(&target.join("lumenis.db")).unwrap();
    assert_eq!(moved.note_text(id).unwrap(), "текст");
    assert_eq!(s.store.note_text(id).unwrap(), "текст");
    // Папку, де вже є дані, лише відкриваємо.
    s.store.relocate(&target).unwrap();
    std::fs::remove_dir_all(target).unwrap();
}

fn subtask(id: Option<i64>, title: &str, done: bool) -> SubtaskInput {
    SubtaskInput { id, title: title.into(), done }
}

#[test]
fn checklist_keeps_its_order_and_marks() {
    let mut s = sandbox("checklist");
    let mut input = task("Projekt", None, None);
    input.subtasks = vec![subtask(None, "Макет", false), subtask(None, "  ", false), subtask(None, "Код", false)];
    let id = s.store.create_task(s.subject, &input).unwrap();
    let read = |s: &Sandbox| s.store.tasks(s.semester).unwrap()[0].subtasks.clone();
    let items = read(&s);
    assert_eq!(items.iter().map(|i| i.title.as_str()).collect::<Vec<_>>(), ["Макет", "Код"]);

    s.store.set_subtask_done(items[1].id, true).unwrap();
    assert!(read(&s)[1].done && !read(&s)[0].done);

    // Перший пункт прибрали, другий перейменували, третій додали перед ним.
    input.subtasks = vec![subtask(None, "Тести", false), subtask(Some(items[1].id), "Код і звіт", true)];
    s.store.update_task(id, &input).unwrap();
    let now = read(&s);
    assert_eq!(now.iter().map(|i| (i.title.as_str(), i.done)).collect::<Vec<_>>(), [("Тести", false), ("Код і звіт", true)]);
    assert_eq!(now[1].id, items[1].id);

    s.store.delete_task(id).unwrap();
    assert!(s.store.set_subtask_done(items[1].id, false).is_err());
}

fn grade(title: &str, unit: Unit, value: f64, task_id: Option<i64>) -> GradeInput {
    GradeInput { task_id, title: title.into(), unit, value, date: day(12, 3) }
}

#[test]
fn percents_are_converted_for_the_average() {
    let mut s = sandbox("grades");
    let average = |s: &Sandbox| s.store.subjects(s.semester).unwrap()[0].average;
    assert_eq!(average(&s), None);
    let id = s.store.create_task(s.subject, &task("Plakat", None, None)).unwrap();
    s.store.create_grade(s.subject, &grade("Kolokwium", Unit::Scale, 5.0, None)).unwrap();
    let percent = s.store.create_grade(s.subject, &grade("Plakat", Unit::Percent, 80.0, Some(id))).unwrap();
    assert_eq!(average(&s), Some(4.75));

    let mut study = s.store.study().unwrap();
    let marks: Vec<f64> = [0.0, 49.9, 50.0, 60.0, 79.9, 89.0, 90.0, 100.0].map(|p| study.mark(p)).into();
    assert_eq!(marks, [2.0, 2.0, 3.0, 3.5, 4.0, 4.5, 5.0, 5.0]);
    study.scale = [51.0, 61.0, 71.0, 81.0, 91.0];
    s.store.save_study(&study).unwrap();
    assert_eq!(average(&s), Some(4.5));
    study.scale[1] = 40.0;
    assert!(s.store.save_study(&study).is_err());

    // Одне завдання — одна оцінка, але наявну можна змінювати.
    assert!(s.store.create_grade(s.subject, &grade("Ще раз", Unit::Scale, 4.0, Some(id))).is_err());
    s.store.update_grade(percent, &grade("Plakat", Unit::Percent, 95.0, Some(id))).unwrap();
    assert_eq!(average(&s), Some(5.0));
    for (unit, value) in [(Unit::Scale, 1.5), (Unit::Scale, 5.5), (Unit::Percent, 101.0), (Unit::Percent, f64::NAN)] {
        assert!(s.store.create_grade(s.subject, &grade("x", unit, value, None)).is_err());
    }

    // Оцінка переживає видалене завдання.
    s.store.delete_task(id).unwrap();
    let left = s.store.grades(s.semester).unwrap();
    assert_eq!(left.iter().filter(|g| g.task_id.is_none()).count(), 2);
    s.store.delete_grade(percent).unwrap();
    assert_eq!(s.store.grades(s.semester).unwrap().len(), 1);
}

#[test]
fn grades_without_a_number_stay_out_of_the_average() {
    let mut s = sandbox("pass");
    let average = |s: &Sandbox| s.store.subjects(s.semester).unwrap()[0].average;
    let id = s.store.create_grade(s.subject, &grade("Projekt", Unit::Pass, 1.0, None)).unwrap();
    s.store.create_grade(s.subject, &grade("Wejściówka", Unit::Pass, 0.0, None)).unwrap();
    assert!(s.store.grades(s.semester).unwrap().iter().all(|g| g.unit == Unit::Pass && g.mark.is_none()));
    assert_eq!(average(&s), None);
    s.store.create_grade(s.subject, &grade("Kolokwium", Unit::Scale, 4.0, None)).unwrap();
    assert_eq!(average(&s), Some(4.0));
    assert!(s.store.create_grade(s.subject, &grade("x", Unit::Pass, 3.0, None)).is_err());

    // Викладач згодом поставив число.
    s.store.update_grade(id, &grade("Projekt", Unit::Scale, 5.0, None)).unwrap();
    assert_eq!(average(&s), Some(4.5));
}

#[test]
fn pinned_subject_goes_first_without_counting_as_changed() {
    let mut s = sandbox("pin");
    let last = s.store.create_subject(s.semester, &subject("Zarządzanie", "lecture")).unwrap();
    let changed = s.store.subjects(s.semester).unwrap()[1].updated_at;
    std::thread::sleep(Clock::from_millis(1100));
    s.store.pin_subject(last, true).unwrap();
    let first = s.store.subjects(s.semester).unwrap().remove(0);
    assert_eq!((first.id, first.pinned, first.updated_at), (last, true, changed));
    s.store.pin_subject(last, false).unwrap();
    assert_eq!(s.store.subjects(s.semester).unwrap()[0].id, s.subject);
}

fn at(date: NaiveDate, hour: u32, minute: u32) -> NaiveDateTime {
    date.and_hms_opt(hour, minute, 0).unwrap()
}

/// Дні відлічуються від сьогодні, бо щойно введені минулі терміни не нагадуються.
fn ahead(days: i64) -> NaiveDate {
    Local::now().date_naive() + Duration::days(days)
}

#[test]
fn reminder_comes_once_before_the_deadline() {
    let mut s = sandbox("remind");
    let mut input = task("Лаб 4", None, Some(ahead(10)));
    let id = s.store.create_task(s.subject, &input).unwrap();
    // Без часу години відлічуються від вечора.
    assert_eq!(remind_at(ahead(10), None, 24), at(ahead(9), 18, 0));
    assert!(s.store.claim_reminders(at(ahead(9), 17, 59)).unwrap().is_empty());
    assert!(s.store.reminders(at(ahead(9), 17, 59)).unwrap().is_empty());

    let claimed = s.store.claim_reminders(at(ahead(9), 18, 0)).unwrap();
    assert_eq!((claimed.len(), claimed[0].when(ahead(9))), (1, "завтра".to_string()));
    // Другий процес із тією самою базою вже нічого не отримає.
    let mut other = Store::open_current(&s.dir.join("lumenis.db")).unwrap().unwrap();
    assert!(other.claim_reminders(at(ahead(9), 18, 1)).unwrap().is_empty());
    s.store.release_reminder(&claimed[0]).unwrap();
    assert_eq!(other.claim_reminders(at(ahead(9), 18, 2)).unwrap().len(), 1);

    // Перенесений термін нагадує знову, навіть якщо став ближчим.
    input.due_date = Some(ahead(5));
    input.due_time = Some("14:00".into());
    input.remind_hours = Some(3);
    s.store.update_task(id, &input).unwrap();
    assert!(s.store.claim_reminders(at(ahead(5), 10, 59)).unwrap().is_empty());
    let claimed = s.store.claim_reminders(at(ahead(5), 11, 0)).unwrap();
    assert_eq!(claimed[0].when(ahead(5)), "сьогодні, 14:00");
    // Зміна назви нічого не скидає.
    input.title = "Лаб 5".into();
    s.store.update_task(id, &input).unwrap();
    assert!(s.store.claim_reminders(at(ahead(5), 11, 1)).unwrap().is_empty());
}

#[test]
fn bell_shows_what_is_due_and_forgets_what_is_done() {
    let mut s = sandbox("bell");
    let id = s.store.create_task(s.subject, &task("Лаб", None, Some(ahead(10)))).unwrap();
    let mut quiet = task("Тихе", None, Some(ahead(10)));
    quiet.remind_hours = Some(0);
    s.store.create_task(s.subject, &quiet).unwrap();

    let evening = at(ahead(9), 20, 0);
    let bell = s.store.reminders(evening).unwrap();
    assert_eq!(bell.iter().map(|r| (r.task_id, r.unread, r.overdue)).collect::<Vec<_>>(), [(id, true, false)]);
    s.store.mark_reminders_seen(evening).unwrap();
    assert!(!s.store.reminders(evening).unwrap()[0].unread);

    // Минув термін: знову непрочитане, але системного сповіщення про минуле немає.
    let late = at(ahead(11), 9, 0);
    let bell = s.store.reminders(late).unwrap();
    assert!(bell[0].overdue && bell[0].unread);
    assert!(s.store.claim_reminders(late).unwrap().is_empty());
    s.store.set_task_done(id, true).unwrap();
    assert!(s.store.reminders(late).unwrap().is_empty());

    // Налаштування діє на завдання без власного нагадування.
    s.store.set_task_done(id, false).unwrap();
    s.store.save_study(&Study { remind_hours: 0, ..Study::default() }).unwrap();
    assert!(s.store.reminders(late).unwrap().is_empty());
}

#[test]
fn deadline_entered_too_late_does_not_remind_at_once() {
    let mut s = sandbox("late");
    s.store.create_task(s.subject, &task("Уже", None, Some(ahead(0)))).unwrap();
    let now = Local::now().naive_local();
    assert!(s.store.claim_reminders(now).unwrap().is_empty());
    assert!(s.store.reminders(now).unwrap().iter().all(|r| !r.unread));
}

#[test]
fn background_never_creates_or_updates_the_database() {
    let s = sandbox("background");
    assert!(Store::open_current(&s.dir.join("немає.db")).unwrap().is_none());
    assert!(!s.dir.join("немає.db").exists());
}

fn after(start: Moment, minutes: u64) -> Moment {
    Moment {
        clock: start.clock + Clock::from_secs(minutes * 60),
        date: start.date + Duration::minutes(minutes as i64),
    }
}

fn morning() -> Moment {
    Moment { clock: Instant::now(), date: at(day(12, 1), 10, 0) }
}

#[test]
fn focus_session_counts_work_without_pauses() {
    let mut s = sandbox("focus");
    let id = s.store.create_task(s.subject, &task("Лаб 4", None, None)).unwrap();
    let about = About { subject_id: Some(s.subject), task_id: Some(id), note: " Дейкстра ".into() };
    let start = morning();
    let mut timer = Timer::start(Phase::Focus, 50, s.semester, about, start);
    timer.pause(after(start, 20));
    assert_eq!(timer.elapsed(after(start, 30)), Clock::from_secs(20 * 60));
    timer.resume(after(start, 30));
    assert!(!timer.finished(after(start, 59)));
    assert!(timer.finished(after(start, 60)));
    assert!(s.store.finish_timer(&timer, after(start, 60)).unwrap());

    let sessions = s.store.sessions(s.semester).unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].seconds, 50 * 60);
    assert_eq!(sessions[0].started_at, at(day(12, 1), 10, 0));
    assert_eq!(sessions[0].ended_at, at(day(12, 1), 11, 0));
    assert_eq!(sessions[0].about.note, "Дейкстра");

    // Час лишається в статистиці й без предмета.
    s.store.delete_subject(s.subject).unwrap();
    let sessions = s.store.sessions(s.semester).unwrap();
    assert_eq!((sessions[0].about.subject_id, sessions[0].about.task_id), (None, None));
    s.store.delete_session(sessions[0].id).unwrap();
    assert!(s.store.sessions(s.semester).unwrap().is_empty());
}

#[test]
fn short_focus_and_breaks_are_not_saved() {
    let mut s = sandbox("short-focus");
    let start = morning();
    let short = Timer::start(Phase::Focus, 50, s.semester, About::default(), start);
    assert!(!s.store.finish_timer(&short, after(start, 4)).unwrap());
    let rest = Timer::start(Phase::Break, 10, s.semester, About::default(), start);
    assert!(!s.store.finish_timer(&rest, after(start, 10)).unwrap());
    assert!(s.store.sessions(s.semester).unwrap().is_empty());
    assert!(s.store.finish_timer(&short, after(start, 5)).unwrap());
}

#[test]
fn unfinished_timer_survives_a_restart_paused() {
    let mut s = sandbox("saved-timer");
    let start = morning();
    // Предмет видалили, поки йшов таймер.
    let about = About { subject_id: Some(999), task_id: Some(999), note: String::new() };
    let timer = Timer::start(Phase::Focus, 50, s.semester, about, start);
    s.store.save_timer(Some(&timer), after(start, 12)).unwrap();

    let store = Store::open(&s.dir.join("lumenis.db")).unwrap();
    let saved = store.saved_timer().unwrap().unwrap();
    let next_day = after(start, 24 * 60);
    assert!(!saved.running());
    assert_eq!(saved.elapsed(next_day), Clock::from_secs(12 * 60));

    assert!(s.store.finish_timer(&saved, next_day).unwrap());
    assert!(s.store.saved_timer().unwrap().is_none());
    let session = &s.store.sessions(s.semester).unwrap()[0];
    assert_eq!(session.ended_at, at(day(12, 1), 10, 12));
    assert_eq!(session.about.subject_id, None);
}

#[test]
fn session_task_must_belong_to_its_subject() {
    let mut s = sandbox("session-task");
    let id = s.store.create_task(s.subject, &task("Лаб", None, None)).unwrap();
    let other = s.store.create_subject(s.semester, &subject("Інший", "lab")).unwrap();
    let start = morning();
    let timer = Timer::start(Phase::Focus, 50, s.semester, About::default(), start);
    s.store.finish_timer(&timer, after(start, 50)).unwrap();
    let session = s.store.sessions(s.semester).unwrap()[0].id;
    let about = |subject_id| About { subject_id, task_id: Some(id), note: "Звіт".into() };
    assert!(s.store.update_session(session, &about(Some(other))).is_err());
    assert!(s.store.update_session(session, &about(None)).is_err());
    s.store.update_session(session, &about(Some(s.subject))).unwrap();
    assert_eq!(s.store.sessions(s.semester).unwrap()[0].about, about(Some(s.subject)));
}

/// Файли папки разом із вмістом, без баз.
fn contents(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut found = Vec::new();
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_none_or(|e| e != "db") {
                found.push((path.strip_prefix(dir).unwrap().to_path_buf(), std::fs::read(&path).unwrap()));
            }
        }
    }
    found.sort();
    found
}

/// Папка поза даними, де лежать файли копій; зникає разом із тестом.
struct Outside(PathBuf);

impl Outside {
    fn new(s: &Sandbox) -> Self {
        let dir = s.dir.with_extension("копії");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn names(&self) -> Vec<String> {
        std::fs::read_dir(&self.0).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect()
    }
}

impl Drop for Outside {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn backup_brings_everything_back() {
    let mut s = sandbox("backup");
    let outside = Outside::new(&s);
    let file = outside.0.join("Lumenis.zip");
    let topic = s.store.create_topic(s.subject, &topic("Графи")).unwrap();
    let work = s.source("звіт.pdf", "робота");
    s.store.add_files(topic, Role::Work, None, &[work]).unwrap();
    s.store.create_task(s.subject, &task("Projekt", Some(topic), Some(day(12, 30)))).unwrap();
    let id = s.store.create_note(s.semester, &note("Ідеї", None, &["ШІ"]), "перший текст").unwrap();
    std::fs::create_dir_all(s.dir.join("Порожня папка")).unwrap();
    std::fs::write(s.dir.join("lumenis.v4.db"), "стара база").unwrap();
    s.store.keep_copy("0.1.0").unwrap();
    let before = contents(&s.dir);

    let backup = s.store.export(&file).unwrap();
    assert_eq!(backup.semesters, ["Осінь 2026"]);
    assert_eq!((backup.subjects, backup.topics, backup.tasks, backup.notes), (1, 1, 1, 1));
    let age = Local::now().naive_local() - backup.created.unwrap();
    assert!(age < Duration::minutes(1) && age > -Duration::minutes(1), "{age}");
    assert_eq!(outside.names(), ["Lumenis.zip"]);

    // Після копії дані змінилися.
    s.store.save_note(id, "другий текст", "перший текст").unwrap();
    s.store.delete_topic(topic).unwrap();
    let changed = contents(&s.dir);

    let copy = unpack(&file, &s.dir).unwrap();
    assert_eq!(contents(&s.dir), changed);
    let old = s.store.restore(copy).unwrap();
    assert_eq!(contents(&s.dir), before);
    assert!(s.dir.join("Порожня папка").is_dir());
    assert!(!s.dir.join("lumenis.v4.db").exists());
    assert_eq!(s.store.note_text(id).unwrap(), "перший текст");
    assert_eq!(s.store.topics(s.subject).unwrap().len(), 1);
    // Далі той самий Store пише вже у відновлені дані.
    s.store.create_task(s.subject, &task("Нове", None, None)).unwrap();
    assert_eq!(Store::open(&s.dir.join("lumenis.db")).unwrap().tasks(s.semester).unwrap().len(), 2);

    // Дані до відновлення лежать поруч і відкриваються.
    assert_eq!(contents(&old), changed);
    let previous = Store::open(&old.join("lumenis.db")).unwrap();
    assert!(previous.topics(s.subject).unwrap().is_empty());
    assert_eq!(previous.note_text(id).unwrap(), "другий текст");

    // Друге відновлення того самого дня не зачіпає першої папки.
    let copy = unpack(&file, &s.dir).unwrap();
    let second = s.store.restore(copy).unwrap();
    assert_ne!(old, second);
    std::fs::remove_dir_all(old).unwrap();
    std::fs::remove_dir_all(second).unwrap();
}

#[test]
fn backup_is_not_written_into_the_data_folder() {
    let mut s = sandbox("backup-inside");
    assert!(s.store.export(&s.dir.join("Lumenis.zip")).is_err());
    std::fs::create_dir(s.dir.join("Папка")).unwrap();
    assert!(s.store.export(&s.dir.join("Папка/Lumenis.zip")).is_err());
    assert!(contents(&s.dir).is_empty());
}

#[test]
fn failed_backup_keeps_the_previous_file() {
    let mut s = sandbox("backup-failed");
    let outside = Outside::new(&s);
    let file = outside.0.join("Lumenis.zip");
    s.store.export(&file).unwrap();
    let good = std::fs::read(&file).unwrap();
    std::os::unix::fs::symlink("/немає", s.dir.join("зламане посилання")).unwrap();
    let error = s.store.export(&file).unwrap_err().to_string();
    assert!(error.contains("зламане посилання"), "{error}");
    assert_eq!(std::fs::read(&file).unwrap(), good);
    assert_eq!(outside.names(), ["Lumenis.zip"]);
}

#[test]
fn wrong_and_damaged_backups_leave_data_alone() {
    let mut s = sandbox("backup-damaged");
    let outside = Outside::new(&s);
    let id = s.store.create_note(s.semester, &note("Ідеї", None, &[]), &"текст ".repeat(500)).unwrap();
    let file = outside.0.join("Lumenis.zip");
    s.store.export(&file).unwrap();
    let good = std::fs::read(&file).unwrap();
    let before = contents(&s.dir);
    let fails = |bytes: &[u8]| {
        let bad = outside.0.join("погана.zip");
        std::fs::write(&bad, bytes).unwrap();
        let error = unpack(&bad, &s.dir).err().expect("пошкоджену копію прийнято").to_string();
        // Незавершеного розпакування поруч не лишається.
        let name = format!(".{}-відновлення", s.dir.file_name().unwrap().to_str().unwrap());
        assert!(!s.dir.with_file_name(name).exists());
        error
    };

    assert!(fails(b"not a zip").contains("не резервна копія"));
    assert!(fails(&good[..good.len() / 2]).contains("не резервна копія"));
    let mut flipped = good.clone();
    // Середина стиснутої бази, яка йде в архіві першою.
    flipped[2000] ^= 0xff;
    fails(&flipped);

    // Чужий архів, вихід за межі папки й база з новішої версії.
    let archive = |entries: &[(&str, &[u8])]| {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, bytes) in entries {
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut zip, bytes).unwrap();
        }
        zip.finish().unwrap().into_inner()
    };
    assert!(fails(&archive(&[("Фото.png", b"x")])).contains("не резервна копія"));
    let database = std::fs::read(s.dir.join("lumenis.db")).unwrap();
    fails(&archive(&[("lumenis.db", &database), ("../чуже.md", b"x")]));
    assert!(!s.dir.with_file_name("чуже.md").exists());
    let mut newer = database.clone();
    // user_version у заголовку SQLite.
    newer[60..64].copy_from_slice(&999u32.to_be_bytes());
    let newer = archive(&[("lumenis.db", &newer)]);
    assert!(fails(&newer).contains("новіша версія"));
    std::fs::write(outside.0.join("нова.zip"), newer).unwrap();
    assert!(inspect(&outside.0.join("нова.zip")).unwrap_err().to_string().contains("новіша версія"));

    assert_eq!(contents(&s.dir), before);
    assert!(s.store.note_text(id).unwrap().starts_with("текст"));
}

#[test]
fn subject_files_are_gathered_and_copied_out() {
    let mut s = sandbox("collect");
    let topic_id = s.store.create_topic(s.subject, &topic("Blender")).unwrap();
    let pdf = s.source("Лекція.pdf", "матеріал");
    s.store.add_files(topic_id, Role::Material, None, &[pdf]).unwrap();
    s.store.add_link(topic_id, "example.com", "Сайт").unwrap();
    let work = s.source("Звіт.docx", "робота");
    s.store.add_files(topic_id, Role::Work, None, &[work]).unwrap();
    let task_id = s.store.create_task(s.subject, &task("Лаб 4", None, None)).unwrap();
    let brief = s.source("Умова.pdf", "умова");
    s.store.add_task_files(task_id, &[brief]).unwrap();
    let image = s.source("схема.png", "малюнок");
    s.store.attach(&[image]).unwrap();
    let own = note("Схеми", Some(s.subject), &[]);
    s.store.create_note(s.semester, &own, "![[схема.png]]\n![[схема.png|ще раз]]\n![[Інша нотатка]]\n![[нема.zip]]").unwrap();
    s.store.create_note(s.semester, &note("Чужа", None, &[]), "![[чуже.png]]").unwrap();

    let files = s.store.subject_files(s.subject).unwrap();
    let shown: Vec<_> = files.iter().map(|f| (f.source, f.name.as_str(), f.missing)).collect();
    assert_eq!(
        shown,
        [
            (Source::Material, "Лекція.pdf", false),
            (Source::Material, "Сайт", false),
            (Source::Work, "Звіт.docx", false),
            (Source::Task, "Умова.pdf", false),
            (Source::Note, "схема.png", false),
            (Source::Note, "нема.zip", true),
        ]
    );
    assert_eq!((files[0].place.as_str(), files[3].place.as_str()), ("Тема 1 · Blender", "Лаб 4"));

    assert!(s.store.collect(s.subject, &s.dir.join("Осінь 2026")).is_err());
    let target = std::env::temp_dir().join(format!("lumenis-collect-out-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&target);
    std::fs::create_dir_all(&target).unwrap();
    let saved = s.store.collect(s.subject, &target).unwrap().save().unwrap();
    assert_eq!((saved.copied, saved.missing), (4, 1));
    let folder = target.join("Grafika 2D 3D - лабораторна");
    assert_eq!(saved.folder, folder);
    assert_eq!(read(folder.join("01 Blender/Матеріали/Лекція.pdf")), "матеріал");
    assert_eq!(read(folder.join("01 Blender/Виконане завдання/Звіт.docx")), "робота");
    assert_eq!(read(folder.join("Завдання/Лаб 4/Умова.pdf")), "умова");
    assert_eq!(read(folder.join("Нотатки/схема.png")), "малюнок");
    // Удруге попередні копії лишаються на місці.
    let again = s.store.collect(s.subject, &target).unwrap().save().unwrap();
    assert_eq!(again.folder, target.join("Grafika 2D 3D - лабораторна (2)"));

    let copy = folder.join("Нотатки/схема.png");
    assert!(save_copy(&copy, &copy).is_err());
    assert_eq!(read(&copy), "малюнок");
    save_copy(&copy, &target.join("нова.png")).unwrap();
    assert_eq!(read(target.join("нова.png")), "малюнок");
    std::fs::remove_dir_all(target).unwrap();
}

/// Перед оновленням лишається справна копія бази, а старі копії не накопичуються.
#[test]
fn keeps_copies_before_updates() {
    let mut s = sandbox("update-copies");
    std::fs::write(s.dir.join("lumenis.v4.db"), "копія перед зміною бази").unwrap();
    std::fs::write(s.dir.join("lumenis.db.copy"), "недописане").unwrap();
    s.store.create_topic(s.subject, &topic("Графи")).unwrap();
    for version in ["0.1.0", "0.2.0", "0.3.0", "0.10.0", "0.10.0"] {
        s.store.keep_copy(version).unwrap();
        // Порядок копій визначає час файлу.
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let mut names: Vec<String> = std::fs::read_dir(&s.dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("lumenis.v") || n.ends_with(".copy"))
        .collect();
    names.sort();
    assert_eq!(names, ["lumenis.v0.10.0.db", "lumenis.v0.2.0.db", "lumenis.v0.3.0.db", "lumenis.v4.db"]);

    let copy = Store::open(&s.dir.join("lumenis.v0.10.0.db")).unwrap();
    assert_eq!(copy.topics(s.subject).unwrap().len(), 1);
}

#[test]
fn tiles_keep_the_order_they_were_dragged_to() {
    let mut s = sandbox("order");
    let algebra = s.store.create_subject(s.semester, &subject("Algebra", "lecture")).unwrap();
    let physics = s.store.create_subject(s.semester, &subject("Fizyka", "lab")).unwrap();
    let order = |s: &Sandbox| s.store.subjects(s.semester).unwrap().iter().map(|x| x.id).collect::<Vec<_>>();
    assert_eq!(order(&s), [algebra, physics, s.subject]);
    s.store.order_subjects(&[s.subject, algebra, physics]).unwrap();
    assert_eq!(order(&s), [s.subject, algebra, physics]);
    // Новий предмет стає в кінець, а закріплений — на початок.
    let new = s.store.create_subject(s.semester, &subject("Biologia", "lab")).unwrap();
    assert_eq!(order(&s), [s.subject, algebra, physics, new]);
    s.store.pin_subject(physics, true).unwrap();
    assert_eq!(order(&s), [physics, s.subject, algebra, new]);
}

#[test]
fn activity_counts_work_and_not_what_was_only_added() {
    let mut s = sandbox("activity");
    let today = Local::now().date_naive();
    let active = |s: &Sandbox| s.store.activity(today - Duration::days(7), today).unwrap();
    let topic = s.store.create_topic(s.subject, &topic("Maski")).unwrap();
    let open = s.store.create_task(s.subject, &task("Лаб 1", Some(topic), None)).unwrap();
    let file = s.source("умова.pdf", "x");
    s.store.add_files(topic, Role::Material, None, &[file.clone()]).unwrap();
    assert!(active(&s).is_empty());

    s.store.set_task_done(open, true).unwrap();
    s.store.add_files(topic, Role::Work, None, &[file]).unwrap();
    // Кілька збережень тієї самої сторінки — це одна сторінка.
    for text in ["один", "два"] {
        let page = s.store.page(topic).unwrap();
        s.store.save_page(topic, text, &page).unwrap();
    }
    let days = active(&s);
    assert_eq!(days.len(), 1);
    assert_eq!((days[0].date, days[0].tasks, days[0].pages, days[0].works, days[0].sessions), (today, 1, 1, 1, 0));
}
