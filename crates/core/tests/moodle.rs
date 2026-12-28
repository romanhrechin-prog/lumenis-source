//! Синхронізація від входу до запису в базу. Платформу замінює маленький сервер на цьому ж
//! комп'ютері; курси, назви й файли вигадані.

use chrono::{Local, NaiveDate, NaiveDateTime, TimeZone};
use lumenis_core::moodle::sync::{Ask, Fetched, Snapshot};
use lumenis_core::moodle::{Client, Fault};
use lumenis_core::store::{
    ChangeId, Choice, EventInput, GradeInput, ImportRequest, Moodle, Overview, Role, SemesterInput, Status, Store, SubjectInput,
    SyncReport, TaskInput, TopicInput,
};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

// ---- Платформа ----

#[derive(Default)]
struct Data {
    /// Відповіді на виклики: «функція» або «функція id».
    answers: HashMap<String, Value>,
    files: HashMap<String, Vec<u8>>,
    asked: Vec<String>,
}

struct Platform {
    url: String,
    data: Arc<Mutex<Data>>,
}

fn answer(stream: TcpStream, data: &Mutex<Data>) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let target = line.split(' ').nth(1).unwrap_or_default().to_string();
    let mut length = 0;
    loop {
        let mut header = String::new();
        reader.read_line(&mut header)?;
        if let Some(value) = header.to_lowercase().strip_prefix("content-length:") {
            length = value.trim().parse().unwrap();
        }
        if header.trim().is_empty() {
            break;
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    let body = String::from_utf8(body).unwrap();
    let all = format!("{}&{body}", target.split_once('?').map_or("", |(_, q)| q));
    let field = |name: &str| all.split('&').find_map(|p| p.strip_prefix(&format!("{name}="))).unwrap_or_default();

    let mut data = data.lock().unwrap();
    let reply = if target.starts_with("/login/token.php") {
        match (field("username"), field("password")) {
            ("student", "pass%26word") => json!({"token": "key"}).to_string().into_bytes(),
            _ => json!({"error": "Invalid login", "errorcode": "invalidlogin"}).to_string().into_bytes(),
        }
    } else if let Some(name) = target.strip_prefix("/webservice/pluginfile.php/") {
        assert_eq!(field("token"), "key");
        data.files.get(name.split('?').next().unwrap()).cloned().unwrap_or_else(|| b"{\"error\":\"gone\"}".to_vec())
    } else if field("wstoken") != "key" {
        json!({"exception": "e", "errorcode": "invalidtoken", "message": "bad"}).to_string().into_bytes()
    } else {
        let id = ["courseid", "assignid"].iter().map(|n| field(n)).find(|v| !v.is_empty()).unwrap_or_default();
        let key = format!("{} {id}", field("wsfunction")).trim().to_string();
        data.asked.push(key.clone());
        data.answers.get(&key).cloned().unwrap_or_else(|| json!({"exception": "e", "errorcode": "nopermission", "message": "Немає доступу"})).to_string().into_bytes()
    };
    let mut stream = reader.into_inner();
    write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", reply.len())?;
    stream.write_all(&reply)
}

/// Секунди Unix для місцевого часу, як їх віддає Moodle.
fn unix(month: u32, day: u32, hour: u32, minute: u32) -> i64 {
    let at = date(month, day).and_hms_opt(hour, minute, 0).unwrap();
    Local.from_local_datetime(&at).unwrap().timestamp()
}

impl Platform {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let data = Arc::new(Mutex::new(Data::default()));
        let shared = data.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let _ = answer(stream, &shared);
            }
        });
        let platform = Self { url, data };
        platform.set("core_webservice_get_site_info", json!({"userid": 7, "fullname": "Ян Тестовий", "sitename": "Uczelnia"}));
        platform.set("core_enrol_get_users_courses", json!([
            {"id": 1, "fullname": "INF sem. 3 - Bazy danych - laboratorium 26/27"},
            {"id": 2, "fullname": "INF sem. 3 - Bazy danych - wykład 26/27"},
            {"id": 9, "fullname": "Strefa studenta"},
        ]));
        platform.set("core_course_get_contents 9", json!([]));
        platform.set("core_course_get_contents 1", json!([
            {"id": 100, "section": 0, "name": "Ogólne", "modules": []},
            {"id": 101, "section": 1, "name": "1. Tabele", "modules": [
                {"id": 11, "modname": "resource", "name": "Ćwiczenia 1-10", "contents": [platform.file("cw.pdf", "Ćwiczenia_1-10.pdf", b"one")]},
                {"id": 12, "modname": "resource", "name": "Wstęp", "contents": [platform.file("wstep.pdf", "Wstęp.pdf", b"intro")]},
                {"id": 13, "modname": "assign", "name": "Skrzynka odbiorcza"},
            ]},
            {"id": 102, "section": 2, "name": "2. Widoki", "modules": [
                {"id": 21, "modname": "resource", "name": "Ćwiczenia 11-20", "contents": [platform.file("cw2.pdf", "Ćwiczenia_11-20.pdf", b"second")]},
                {"id": 23, "modname": "assign", "name": "Skrzynka odbiorcza"},
            ]},
            {"id": 103, "section": 3, "name": "Temat 3", "modules": []},
        ]));
        platform.set("core_course_get_contents 2", json!([
            {"id": 201, "section": 1, "name": "Wykład 1 (5.10.2026)", "modules": [
                {"id": 31, "modname": "resource", "name": "Prezentacja", "contents": [platform.file("w1.pdf", "Wykład 1.pdf", b"slides")]},
            ]},
            // Лишилося з минулого року.
            {"id": 202, "section": 2, "name": "Wykład 2 (12.10.2025)", "modules": [
                {"id": 32, "modname": "resource", "name": "Stare", "contents": [platform.file("w2.pdf", "Stare.pdf", b"old")]},
            ]},
        ]));
        platform.due(unix(10, 8, 21, 15), unix(12, 20, 23, 59));
        platform.set("mod_assign_get_submission_status 1013", json!({"lastattempt": {"submission": {
            "status": "submitted", "timemodified": unix(10, 7, 12, 0),
            "plugins": [{"type": "file", "fileareas": [{"files": [{"filename": "praca.zip"}]}]}],
        }}}));
        platform.set("mod_assign_get_submission_status 1023", json!({"lastattempt": {"submission": {"status": "new"}}}));
        platform
    }

    fn set(&self, key: &str, value: Value) {
        self.data.lock().unwrap().answers.insert(key.into(), value);
    }

    fn file(&self, path: &str, name: &str, content: &[u8]) -> Value {
        self.data.lock().unwrap().files.insert(path.into(), content.into());
        json!({"type": "file", "filename": name, "filesize": content.len(), "timemodified": content.len(),
               "fileurl": format!("{}/webservice/pluginfile.php/{path}", self.url)})
    }

    fn due(&self, first: i64, second: i64) {
        self.set("mod_assign_get_assignments", json!({"courses": [{"id": 1, "assignments": [
            {"id": 1013, "cmid": 13, "intro": "<p>Rozwiąż &amp; oddaj</p>", "duedate": first},
            {"id": 1023, "cmid": 23, "duedate": second},
        ]}]}));
    }

    fn client(&self) -> Client {
        let token = Client::sign_in(&self.url, "student", "pass&word").unwrap();
        Client::new(&self.url, &token).unwrap()
    }
}

// ---- Lumenis ----

struct Sandbox {
    dir: PathBuf,
    store: Store,
    semester: i64,
    lab: i64,
    lecture: i64,
    platform: Platform,
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn date(month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, month, day).unwrap()
}

fn now() -> NaiveDateTime {
    date(10, 14).and_hms_opt(12, 0, 0).unwrap()
}

fn sandbox(name: &str) -> Sandbox {
    let dir = std::env::temp_dir().join(format!("lumenis-moodle-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut store = Store::open(&dir.join("lumenis.db")).unwrap();
    let semester = SemesterInput {
        name: "Осінь".into(),
        program: String::new(),
        start_date: date(10, 1),
        end_date: date(12, 31),
    };
    let semester = store.create_semester(&semester).unwrap();
    let mut subject = |kind: &str| {
        let input = SubjectInput {
            name: "Bazy danych".into(),
            kind: kind.into(),
            teacher: String::new(),
            color: None,
            url: String::new(),
            meeting_url: String::new(),
            pinned: false,
        };
        store.create_subject(semester, &input).unwrap()
    };
    let (lab, lecture) = (subject("lab"), subject("lecture"));
    for (day, start) in [(6, "10:00"), (13, "10:00"), (20, "10:00")] {
        let event: EventInput = serde_json::from_value(json!({
            "subject_id": lab, "title": "Bazy danych", "kind": "lab", "date": date(10, day), "start": start,
            "end": "11:30", "room": "", "online": false, "teacher": "", "note": "",
        }))
        .unwrap();
        store.create_event(semester, event).unwrap();
    }
    let platform = Platform::new();
    let account = platform.client().account().unwrap();
    assert_eq!((account.user_id, account.name.as_str()), (7, "Ян Тестовий"));
    let moodle = Moodle {
        site: platform.url.clone(),
        account,
        auto: true,
        confirmed: false,
        checked: None,
        signed_out: false,
        schedules: Default::default(),
    };
    store.save_moodle(Some(&moodle)).unwrap();
    Sandbox { dir, store, semester, lab, lecture, platform }
}

impl Sandbox {
    fn read(&self, search: bool) -> Snapshot {
        let client = self.platform.client();
        let courses = client.courses(7).unwrap();
        let ask: Ask = self.store.moodle_ask(self.semester, &courses, search).unwrap();
        client.snapshot(courses, ask, &self.dir.join("завантажене")).unwrap()
    }

    fn overview(&self, snapshot: &Snapshot) -> Overview {
        self.store.moodle_overview(snapshot, now()).unwrap()
    }

    fn write(&mut self, snapshot: &Snapshot, choice: &Choice) -> SyncReport {
        let files = self.store.moodle_files(snapshot, choice, now()).unwrap();
        let fetched = self.platform.client().fetch(&files, &self.dir.join("завантажене")).unwrap();
        self.store.moodle_write(snapshot, choice, fetched, now()).unwrap()
    }

    fn sync(&mut self) -> SyncReport {
        let snapshot = self.read(false);
        self.write(&snapshot, &Choice::Suggested)
    }

    fn topics(&self, subject: i64) -> Vec<(i64, String, Option<NaiveDate>)> {
        self.store.topics(subject).unwrap().into_iter().map(|t| (t.number, t.title, t.date)).collect()
    }

    fn material(&self, topic: i64) -> Vec<String> {
        self.store.topic_files(topic).unwrap().into_iter().map(|f| f.name).collect()
    }

    fn task(&self, title: &str) -> lumenis_core::store::Task {
        let tasks = self.store.tasks(self.semester).unwrap();
        let mut found = tasks.into_iter().filter(|t| t.title == title);
        let task = found.next().unwrap_or_else(|| panic!("немає завдання «{title}»"));
        assert!(found.next().is_none(), "«{title}» двічі");
        task
    }
}

fn ids(subject: i64, overview: &Overview, keep: impl Fn(&str) -> bool) -> HashSet<ChangeId> {
    let found = overview.subjects.iter().find(|s| s.subject_id == subject).unwrap();
    found.changes.iter().filter(|c| keep(&c.key)).map(|c| ChangeId { subject, key: c.key.clone() }).collect()
}

fn new_task(title: &str, topic_id: i64, due: Option<NaiveDate>) -> TaskInput {
    TaskInput {
        topic_id: Some(topic_id),
        title: title.into(),
        description: String::new(),
        due_date: due,
        due_time: None,
        status: Status::Todo,
        priority: 1,
        remind_hours: None,
        subtasks: vec![],
    }
}

#[test]
fn wrong_password_and_old_key_are_told_apart() {
    let platform = Platform::new();
    assert_eq!(
        Client::sign_in(&platform.url, "student", "ні"),
        Err(Fault::Other("Неправильний логін або пароль.".into()))
    );
    assert_eq!(Client::new(&platform.url, "old").unwrap().account(), Err(Fault::SignedOut));
    let nobody = Client::new("http://127.0.0.1:9", "key").unwrap();
    assert!(matches!(nobody.account(), Err(Fault::Offline(_))));
}

#[test]
fn a_new_course_becomes_topics_materials_and_tasks() {
    let mut s = sandbox("new");
    let report = s.sync();
    assert_eq!((report.topics, report.tasks, report.files, report.failed.len()), (3, 2, 4, 0));

    assert_eq!(
        s.topics(s.lab),
        [(1, "Tabele".to_string(), Some(date(10, 6))), (2, "Widoki".to_string(), Some(date(10, 13)))]
    );
    // Торішня лекція не потрапляє в цей семестр.
    assert_eq!(s.topics(s.lecture), [(1, "Wykład 1".to_string(), Some(date(10, 5)))]);
    let first = s.store.topics(s.lab).unwrap()[0].id;
    let lecture = s.store.topics(s.lecture).unwrap()[0].id;
    assert_eq!(s.material(first), ["Wstęp.pdf"]);
    assert_eq!(s.material(lecture), ["Wykład 1.pdf"]);

    let done = s.task("Ćwiczenia_1-10");
    assert_eq!((done.topic_id, done.status, done.completed_on), (Some(first), Status::Done, Some(date(10, 7))));
    assert_eq!((done.due_date, done.due_time.as_deref()), (Some(date(10, 8)), Some("21:15")));
    assert_eq!((done.files[0].name.as_str(), done.description.as_str()), ("Ćwiczenia_1-10.pdf", "Rozwiąż & oddaj"));
    let open = s.task("Ćwiczenia_11-20");
    assert_eq!((open.status, open.due_date), (Status::Todo, Some(date(12, 20))));

    let subject = s.store.subjects(s.semester).unwrap().into_iter().find(|x| x.id == s.lab).unwrap();
    assert_eq!(subject.url, format!("{}/course/view.php?id=1", s.platform.url));

    // Удруге нічого нового немає, і про здане платформу вже не питають.
    s.platform.data.lock().unwrap().asked.clear();
    let snapshot = s.read(true);
    assert_eq!(s.overview(&snapshot).waiting(), 0);
    let asked = s.platform.data.lock().unwrap().asked.clone();
    assert!(asked.contains(&"mod_assign_get_submission_status 1023".into()));
    assert!(!asked.contains(&"mod_assign_get_submission_status 1013".into()));
    assert_eq!(s.sync(), SyncReport::default());
}

#[test]
fn records_made_by_hand_are_completed_and_not_repeated() {
    let mut s = sandbox("hand");
    let input = |n, title: &str| TopicInput { number: Some(n), title: title.into(), date: None };
    let first = s.store.create_topic(s.lab, &input(1, "Tabele")).unwrap();
    let second = s.store.create_topic(s.lab, &input(2, "Моя назва")).unwrap();
    let one = s.store.create_task(s.lab, &new_task("Вправи про таблиці", first, None)).unwrap();
    let two = s.store.create_task(s.lab, &new_task("Вправи про види", second, Some(date(10, 30)))).unwrap();
    for (task, name) in [(one, "Ćwiczenia_1-10.pdf"), (two, "Ćwiczenia_11-20.pdf")] {
        let path = s.dir.join(name);
        std::fs::write(&path, "x").unwrap();
        s.store.add_task_files(task, &[path]).unwrap();
    }
    let report = s.sync();
    assert_eq!((report.topics, report.tasks, report.due, report.done), (1, 0, 1, 1));
    assert_eq!(s.store.topics(s.lab).unwrap().len(), 2);
    let task = s.task("Вправи про таблиці");
    assert_eq!((task.due_date, task.status, task.files.len()), (Some(date(10, 8)), Status::Done, 1));
    // Свій термін користувача лишається.
    assert_eq!(s.task("Вправи про види").due_date, Some(date(10, 30)));
}

#[test]
fn a_moved_due_date_follows_unless_the_user_changed_it() {
    let mut s = sandbox("due");
    s.sync();
    s.platform.due(unix(10, 8, 21, 15), unix(12, 22, 23, 59));
    assert_eq!(s.sync().due, 1);
    let task = s.task("Ćwiczenia_11-20");
    assert_eq!(task.due_date, Some(date(12, 22)));

    let mine = new_task("Ćwiczenia_11-20", task.topic_id.unwrap(), Some(date(12, 1)));
    s.store.update_task(task.id, &mine).unwrap();
    s.platform.due(unix(10, 8, 21, 15), unix(12, 24, 23, 59));
    assert_eq!(s.sync(), SyncReport::default());
    assert_eq!(s.task("Ćwiczenia_11-20").due_date, Some(date(12, 1)));
}

#[test]
fn deleted_and_declined_things_do_not_return() {
    let mut s = sandbox("declined");
    let snapshot = s.read(true);
    let overview = s.overview(&snapshot);
    let mut offered = ids(s.lab, &overview, |_| true);
    offered.extend(ids(s.lecture, &overview, |_| true));
    // Від усієї лекції відмовилися, у лабораторній прийняли все.
    let accepted = ids(s.lab, &overview, |_| true);
    let report = s.write(&snapshot, &Choice::Picked { offered, accepted, schedule: false });
    assert_eq!((report.topics, report.tasks), (2, 2));
    assert!(s.topics(s.lecture).is_empty());
    let task = s.task("Ćwiczenia_11-20").id;
    s.store.delete_task(task).unwrap();

    let snapshot = s.read(true);
    let overview = s.overview(&snapshot);
    assert_eq!(overview.waiting(), 0);
    assert!(overview.declined > 0);
    assert_eq!(s.sync(), SyncReport::default());

    // Відхилене можна побачити знову, але саме воно не запишеться.
    let snapshot = Snapshot { declined: true, ..s.read(true) };
    let overview = s.overview(&snapshot);
    assert!(overview.waiting() > 0);
    assert!(overview.subjects.iter().flat_map(|x| &x.changes).all(|c| !c.suggested));
    let accepted = ids(s.lecture, &overview, |_| true);
    let report = s.write(&snapshot, &Choice::Picked { offered: accepted.clone(), accepted, schedule: false });
    assert_eq!((report.topics, report.files), (1, 1));
}

#[test]
fn a_named_section_renames_only_its_own_topic() {
    let mut s = sandbox("rename");
    let with = |name: &str, file: &str| {
        json!([{"id": 201, "section": 1, "name": name, "modules": [
            {"id": 31, "modname": "resource", "name": "P", "contents": [s.platform.file(file, "P.pdf", b"slides")]},
        ]}])
    };
    let (plain, named, again) = (with("Temat 1", "a"), with("1. Indeksy", "a"), with("1. Klucze", "a"));
    let title = |s: &Sandbox| s.topics(s.lecture)[0].1.clone();
    s.platform.set("core_course_get_contents 2", plain);
    s.sync();
    assert_eq!(title(&s), "Temat 1");
    s.platform.set("core_course_get_contents 2", named);
    s.sync();
    assert_eq!(title(&s), "Indeksy");
    let topic = s.store.topics(s.lecture).unwrap()[0].id;
    s.store.update_topic(topic, &TopicInput { number: Some(1), title: "Моя".into(), date: None }).unwrap();
    s.platform.set("core_course_get_contents 2", again);
    s.sync();
    assert_eq!(title(&s), "Моя");
}

#[test]
fn a_lost_file_waits_for_the_next_time() {
    let mut s = sandbox("lost");
    s.platform.data.lock().unwrap().files.remove("w1.pdf");
    let report = s.sync();
    assert_eq!(report.failed, ["Wykład 1.pdf"]);
    s.platform.file("w1.pdf", "Wykład 1.pdf", b"slides");
    assert_eq!(s.sync(), SyncReport { files: 1, ..Default::default() });
    // Файл з чужої адреси не завантажуємо: ключ доступу туди не піде.
    let client = s.platform.client();
    let snapshot = s.read(false);
    let mut file = snapshot.loaded[&2].sections[0].modules[0].files[0].clone();
    file.url = file.url.replace("127.0.0.1", "localhost");
    assert_eq!(client.fetch(&[file], &s.dir.join("чуже")).unwrap().failed, ["Wykład 1.pdf"]);
    // Без завантаженого файлу тема є, а матеріал чекає.
    let mut other = sandbox("lost-all");
    let snapshot = other.read(false);
    other.store.moodle_write(&snapshot, &Choice::Suggested, Fetched::default(), now()).unwrap();
    let topic = other.store.topics(other.lecture).unwrap()[0].id;
    assert!(other.store.topic_files(topic).unwrap().iter().all(|f| f.role != Role::Material));
}

#[test]
fn a_course_can_be_changed_or_switched_off() {
    let mut s = sandbox("link");
    s.store.link_course(s.lecture, None).unwrap();
    let snapshot = s.read(false);
    assert!(!snapshot.loaded.contains_key(&2));
    let report = s.write(&snapshot, &Choice::Suggested);
    assert_eq!((report.topics, s.topics(s.lecture).len()), (2, 0));
}

#[test]
fn the_schedule_is_updated_from_the_same_file() {
    let mut s = sandbox("schedule");
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/schedule.xlsx");
    let bytes = std::fs::read(&fixture).unwrap();
    let shelf = |name: &str| {
        json!([{"id": 901, "section": 5, "name": "Plany zajęć", "modules": [
            {"id": 91, "modname": "folder", "name": "Studia stacjonarne", "contents": [s.platform.file("plan", name, &bytes)]},
        ]}])
    };
    let content = shelf("plan st II.xlsx");
    s.platform.set("core_course_get_contents 9", content);

    // Поки розклад не імпортували, Lumenis лише показує, з чого вибрати.
    let snapshot = s.read(true);
    let overview = s.overview(&snapshot);
    assert!(overview.schedule.is_none());
    assert_eq!(overview.schedules.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["plan st II.xlsx"]);

    // Після ручного імпорту файл знаходиться за назвою.
    let path = s.dir.join("plan st II.xlsx");
    std::fs::copy(&fixture, &path).unwrap();
    let request = ImportRequest { path, profile: None, skipped: vec![] };
    let all = s.store.apply_import(s.semester, &request, true).unwrap().added;
    s.sync();
    assert_eq!(s.store.moodle().unwrap().unwrap().schedules[&s.semester].name, "plan st II.xlsx");

    // Викладено нову версію: повертається видалене заняття.
    let event = s.store.events(s.semester, date(1, 1), date(12, 31)).unwrap().into_iter().find(|e| e.imported).unwrap();
    s.store.delete_event(event.id).unwrap();
    assert_eq!(s.sync().schedule, None);
    let mut newer = s.platform.file("plan", "plan st II.xlsx", &bytes);
    newer["timemodified"] = json!(5);
    s.platform.set("core_course_get_contents 9", json!([
        {"id": 901, "section": 5, "name": "Plany zajęć", "modules": [{"id": 91, "modname": "folder", "name": "S", "contents": [newer]}]},
    ]));
    let snapshot = s.read(false);
    let change = s.overview(&snapshot).schedule.unwrap();
    assert_eq!((change.summary.added, change.summary.unchanged, change.risky), (1, all - 1, false));
    assert_eq!(s.write(&snapshot, &Choice::Suggested).schedule.unwrap().added, 1);
    assert_eq!(s.sync().schedule, None);
}

// ---- Оцінки ----

fn journal(items: Value) -> Value {
    json!({"usergrades": [{"gradeitems": items}]})
}

fn points(id: i64, name: &str, assignment: Option<i64>, raw: f64, max: f64, graded: i64) -> Value {
    json!({"id": id, "itemname": name, "itemtype": "mod", "itemmodule": if assignment.is_some() { "assign" } else { "quiz" },
           "iteminstance": assignment.unwrap_or(1), "graderaw": raw, "grademin": 0, "grademax": max, "gradedategraded": graded})
}

const JOURNAL: &str = "gradereport_user_get_grade_items 1";

#[test]
fn grades_arrive_with_their_tasks_and_follow_the_teacher() {
    let mut s = sandbox("grades");
    let set = |s: &Sandbox, first: f64| {
        s.platform.set(JOURNAL, journal(json!([
            points(1, "Skrzynka odbiorcza", Some(1013), first, 5.0, unix(10, 9, 9, 0)),
            points(2, "Kartkówka", None, 17.0, 20.0, unix(10, 10, 9, 0)),
            points(3, "Торішня", None, 20.0, 20.0, unix(3, 10, 9, 0)),
        ])));
    };
    set(&s, 4.5);
    assert_eq!(s.sync().grades, 2);
    let grades = s.store.grades(s.semester).unwrap();
    let task = s.task("Ćwiczenia_1-10").id;
    let short: Vec<_> = grades.iter().map(|g| (g.title.as_str(), g.value, g.task_id, g.date)).collect();
    assert_eq!(short, [("Kartkówka", 85.0, None, date(10, 10)), ("Ćwiczenia_1-10", 4.5, Some(task), date(10, 9))]);
    assert_eq!(s.sync(), SyncReport::default());

    // Викладач виправив оцінку, потім її виправив сам користувач.
    set(&s, 5.0);
    assert_eq!(s.sync(), SyncReport { grades: 1, ..Default::default() });
    let id = grades[1].id;
    let value = |s: &Sandbox| s.store.grades(s.semester).unwrap().iter().find(|g| g.id == id).map(|g| g.value);
    assert_eq!(value(&s), Some(5.0));
    let mine: GradeInput = serde_json::from_value(json!({
        "task_id": task, "title": "Моя", "unit": "scale", "value": 4.0, "date": date(10, 9),
    }))
    .unwrap();
    s.store.update_grade(id, &mine).unwrap();
    set(&s, 3.0);
    assert_eq!(s.sync(), SyncReport::default());
    assert_eq!(value(&s), Some(4.0));
    // Видалена не повертається.
    s.store.delete_grade(id).unwrap();
    assert_eq!(s.sync(), SyncReport::default());
}

#[test]
fn a_grade_written_by_hand_is_not_repeated() {
    let mut s = sandbox("grades-hand");
    s.sync();
    let task = s.task("Ćwiczenia_1-10").id;
    let mut by_hand = |task: Option<i64>, title: &str, value: f64| {
        let input = json!({"task_id": task, "title": title, "unit": "scale", "value": value, "date": date(10, 9)});
        s.store.create_grade(s.lab, &serde_json::from_value(input).unwrap()).unwrap();
    };
    by_hand(Some(task), "Перша лаба", 4.0);
    by_hand(None, "Усна відповідь", 3.0);
    let mut manual = points(7, "Odpowiedź", None, 3.0, 5.0, unix(10, 12, 9, 0));
    manual["itemmodule"] = Value::Null;
    manual["itemtype"] = json!("manual");
    s.platform.set(JOURNAL, journal(json!([points(1, "Skrzynka", Some(1013), 4.5, 5.0, unix(10, 9, 9, 0)), manual])));
    // Схожу на вже записану оцінку лишаємо на рішення користувача.
    assert_eq!(s.sync(), SyncReport::default());
    assert_eq!(s.store.grades(s.semester).unwrap().len(), 2);
    let snapshot = s.read(false);
    assert_eq!(s.overview(&snapshot).waiting(), 1);
}

// ---- Кімнати онлайн-занять ----

#[test]
fn an_online_lesson_gets_the_room_of_its_day() {
    let mut s = sandbox("rooms");
    let url = s.platform.url.clone();
    let room = |id: i64, name: &str| {
        json!({"id": id, "modname": "bigbluebuttonbn", "name": name, "url": format!("{url}/mod/bigbluebuttonbn/view.php?id={id}")})
    };
    let mut hidden = room(45, "Wykład (19.10.2026)");
    hidden["uservisible"] = json!(false);
    s.platform.set("core_course_get_contents 2", json!([
        {"id": 200, "section": 0, "name": "Ogólne", "modules": [room(40, "Sala wykładowa")]},
        {"id": 201, "section": 1, "name": "Wykład 1 (5.10.2026)", "modules": [room(41, "cz. 1"), room(42, "cz. 2")]},
        {"id": 202, "section": 2, "name": "Wykład 2 (12.10.2026)", "modules": [room(43, "Zajęcia")]},
        {"id": 203, "section": 3, "name": "Wykład 3", "modules": [hidden]},
    ]));
    for (day, online) in [(5, true), (12, false), (19, true), (26, false)] {
        let event: EventInput = serde_json::from_value(json!({
            "subject_id": s.lecture, "title": "Bazy danych", "kind": "lecture", "date": date(10, day), "start": "16:00",
            "end": "18:00", "room": "", "online": online, "teacher": "", "note": "",
        }))
        .unwrap();
        s.store.create_event(s.semester, event).unwrap();
    }
    s.sync();
    let names = |s: &Sandbox, day: u32, hour: u32| -> Vec<String> {
        let at = date(10, day).and_hms_opt(hour, 30, 0).unwrap();
        let events = s.store.events_at(s.semester, date(10, day), date(10, day), at).unwrap();
        let event = events.into_iter().find(|e| e.subject_id == Some(s.lecture)).unwrap();
        assert!(event.synced);
        assert_eq!(s.store.event_rooms(event.id, at).unwrap(), event.rooms);
        event.rooms.into_iter().map(|r| r.name).collect()
    };
    assert_eq!(names(&s, 5, 15), ["cz. 1", "cz. 2"]);
    assert_eq!(names(&s, 5, 17), ["cz. 2", "cz. 1"]);
    // Заняття в аудиторії теж має кімнату, якщо її створили саме на цей день.
    assert_eq!(names(&s, 12, 15), ["Zajęcia"]);
    assert_eq!(names(&s, 19, 15), ["Sala wykładowa"]);
    assert!(names(&s, 26, 15).is_empty());

    // Власне посилання важливіше за сталу кімнату, але не за кімнату цього дня.
    let input: SubjectInput = serde_json::from_value(json!({
        "name": "Bazy danych", "kind": "lecture", "teacher": "", "color": null, "url": "", "pinned": false,
        "meeting_url": "https://zoom.us/j/1",
    }))
    .unwrap();
    s.store.update_subject(s.lecture, &input).unwrap();
    assert_eq!(names(&s, 19, 15), ["", "Sala wykładowa"]);
    assert_eq!(names(&s, 5, 15), ["cz. 1", "cz. 2", ""]);

    s.platform.set("mod_bigbluebuttonbn_can_join", json!({"can_join": false, "cmid": 41}));
    assert_eq!(s.platform.client().is_open(41), Some(false));
    s.store.link_course(s.lecture, None).unwrap();
    assert_eq!(s.store.event_course(1).unwrap(), Some((s.lab, 1)));
}
