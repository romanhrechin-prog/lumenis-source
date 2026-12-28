//! Синхронізація двох комп'ютерів. Google замінює маленький сервер на цьому ж комп'ютері.

mod google;

use google::Google;
use lumenis_core::drive::sync::Sync;
use lumenis_core::drive::{Conflict, Device, Drive, Fault, Outcome, Service, Side, SignIn};
use lumenis_core::store::{inspect, NoteInput, SemesterInput, Store, SubjectInput};
use serde_json::json;
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;

struct Computer {
    dir: PathBuf,
    store: Mutex<Store>,
    drive: Drive,
    device: Device,
}

fn folder() -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!("lumenis-drive-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

impl Drop for Computer {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.dir.parent().unwrap());
    }
}

impl Computer {
    fn new(google: &Google, name: &str) -> Self {
        let dir = folder().join("Lumenis");
        let store = Mutex::new(Store::open(&dir.join("lumenis.db")).unwrap());
        let device = Device { id: name.into(), name: name.into() };
        Self { dir, store, drive: Drive::new(&Service::local(&google.url), "key"), device }
    }

    fn attempt(&self, choice: Option<(Side, &str)>, thorough: bool) -> Result<Outcome, Fault> {
        Sync { drive: &self.drive, store: &self.store, device: &self.device, thorough, progress: &|_| {} }.run(choice)
    }

    fn sync(&self) -> Outcome {
        self.attempt(None, false).unwrap()
    }

    fn conflict(&self) -> Conflict {
        match self.sync() {
            Outcome::Conflict(conflict) => conflict,
            other => panic!("{other:?}"),
        }
    }

    fn store(&self) -> std::sync::MutexGuard<'_, Store> {
        self.store.lock().unwrap()
    }

    fn semester(&self, name: &str) -> i64 {
        let date = |text: &str| text.parse().unwrap();
        let input = SemesterInput { name: name.into(), program: String::new(), start_date: date("2026-10-01"), end_date: date("2027-02-15") };
        self.store().create_semester(&input).unwrap()
    }

    fn subject(&self, semester: i64, name: &str) -> i64 {
        let input: SubjectInput = serde_json::from_value(json!({
            "name": name, "kind": "lab", "teacher": "", "url": "", "meeting_url": "", "pinned": false, "color": null
        })).unwrap();
        self.store().create_subject(semester, &input).unwrap()
    }

    fn note(&self, semester: i64, title: &str, text: &str) -> i64 {
        let input: NoteInput = serde_json::from_value(json!({"title": title, "subject_id": null, "tags": []})).unwrap();
        self.store().create_note(semester, &input, text).unwrap()
    }

    fn subjects(&self) -> Vec<String> {
        let store = self.store();
        let semesters = store.semesters().unwrap();
        semesters.iter().flat_map(|s| store.subjects(s.id).unwrap()).map(|s| s.name).collect()
    }

    /// Усі файли з даними, без службових.
    fn files(&self) -> BTreeMap<String, Vec<u8>> {
        fn walk(root: &Path, dir: &Path, found: &mut BTreeMap<String, Vec<u8>>) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                let name = path.strip_prefix(root).unwrap().to_str().unwrap().to_string();
                if name.starts_with("lumenis.") || name.starts_with(".sync") || name.starts_with("Видалене") {
                } else if path.is_dir() {
                    walk(root, &path, found);
                } else {
                    found.insert(name, std::fs::read(&path).unwrap());
                }
            }
        }
        let mut found = BTreeMap::new();
        walk(&self.dir, &self.dir, &mut found);
        found
    }

    fn write(&self, name: &str, bytes: &[u8]) {
        let path = self.dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    fn copies(&self) -> Vec<PathBuf> {
        let all = std::fs::read_dir(self.dir.parent().unwrap()).unwrap().flatten().map(|e| e.path());
        all.filter(|p| p.extension().is_some_and(|e| e == "zip")).collect()
    }
}

/// Два комп'ютери з однаковими даними.
fn pair(google: &Google) -> (Computer, Computer, i64) {
    let (a, b) = (Computer::new(google, "A"), Computer::new(google, "B"));
    let semester = a.semester("Семестр 3");
    a.subject(semester, "Bazy danych");
    a.note(semester, "План", "перший");
    assert_eq!(a.sync(), Outcome::Sent);
    assert_eq!(b.sync(), Outcome::Received { copy: None });
    (a, b, semester)
}

#[test]
fn second_computer_gets_everything_and_changes_travel_both_ways() {
    let google = Google::start(0);
    let (a, b, semester) = pair(&google);
    assert_eq!(b.subjects(), ["Bazy danych"]);
    assert_eq!(b.files(), a.files());
    assert!(!a.files().is_empty());
    assert_eq!((a.sync(), b.sync()), (Outcome::Same, Outcome::Same));

    // Великий файл іде іншим шляхом, ніж малі.
    let large: Vec<u8> = (0..6_000_000u32).map(|n| (n / 7) as u8).collect();
    b.write("Вкладення/велике.bin", &large);
    b.write("Вкладення/порожнє.txt", b"");
    b.subject(semester, "Sieci");
    assert_eq!(b.sync(), Outcome::Sent);
    assert_eq!(a.sync(), Outcome::Received { copy: None });
    assert_eq!(a.subjects(), ["Bazy danych", "Sieci"]);
    assert_eq!(a.files(), b.files());

    // Перейменоване не передається ще раз і не потрапляє у «Видалене», а видалене потрапляє.
    let before = google.data.lock().unwrap().received;
    std::fs::rename(a.dir.join("Вкладення/велике.bin"), a.dir.join("Вкладення/нове.bin")).unwrap();
    std::fs::remove_file(a.dir.join("Вкладення/порожнє.txt")).unwrap();
    assert_eq!(a.sync(), Outcome::Sent);
    assert_eq!(b.sync(), Outcome::Received { copy: None });
    assert_eq!(b.files(), a.files());
    assert_eq!(google.data.lock().unwrap().received, before + 1, "лише база");
    let trash: Vec<_> = std::fs::read_dir(b.dir.join("Видалене")).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
    assert!(trash.len() == 1 && trash[0].ends_with("порожнє.txt"), "{trash:?}");
}

#[test]
fn own_things_of_each_computer_stay_and_do_not_count_as_changes() {
    let google = Google::start(0);
    let (a, b, first) = pair(&google);
    let second = a.semester("Семестр 4");
    a.store().activate_semester(second).unwrap();
    assert_eq!(a.sync(), Outcome::Sent);
    b.sync();
    // Який семестр відкрито — справа кожного комп'ютера.
    b.store().activate_semester(first).unwrap();
    assert_eq!(b.sync(), Outcome::Same);
    a.subject(first, "Sieci");
    a.sync();
    assert_eq!(b.sync(), Outcome::Received { copy: None });
    assert!(b.store().semesters().unwrap().iter().any(|s| s.id == first && s.active));
}

#[test]
fn user_chooses_when_both_changed() {
    for side in [Side::Here, Side::Drive] {
        let google = Google::start(0);
        let (a, b, semester) = pair(&google);
        a.subject(semester, "З першого");
        b.subject(semester, "З другого");
        b.write("Вкладення/лише тут.txt", b"b");
        assert_eq!(a.sync(), Outcome::Sent);
        let conflict = b.conflict();
        assert_eq!((conflict.device.as_str(), conflict.first), ("A", false));
        assert_eq!((conflict.here.subjects, conflict.drive.subjects), (2, 2));
        // Поки не вибрано, нічого не змінюється.
        assert_eq!(b.subjects(), ["Bazy danych", "З другого"]);
        assert_eq!(b.conflict(), conflict);

        let copy = match (side, b.attempt(Some((side, &conflict.version)), false).unwrap()) {
            (Side::Here, Outcome::Kept { copy }) | (Side::Drive, Outcome::Received { copy: Some(copy) }) => copy,
            other => panic!("{other:?}"),
        };
        let (kept, lost) = if side == Side::Here { ("З другого", "З першого") } else { ("З першого", "З другого") };
        a.sync();
        assert_eq!(a.subjects(), ["Bazy danych", kept]);
        assert_eq!(b.subjects(), a.subjects());
        assert_eq!(a.files(), b.files());
        assert_eq!((a.sync(), b.sync()), (Outcome::Same, Outcome::Same));

        // Друга версія ціла й відкривається через «Відновити з копії».
        assert_eq!(b.copies(), [copy.clone()]);
        assert_eq!(inspect(&copy).unwrap().subjects, 2);
        let unpacked = lumenis_core::store::unpack(&copy, &b.dir).unwrap();
        b.store().restore(unpacked).unwrap();
        assert_eq!(b.subjects(), ["Bazy danych", lost]);
        // Відновлене не замінює мовчки того, що на Drive.
        assert!(b.conflict().first);
    }
}

#[test]
fn same_changes_and_first_meeting() {
    let google = Google::start(0);
    let (a, b, semester) = pair(&google);
    // Обидва зробили те саме: питати нема про що.
    a.subject(semester, "Sieci");
    b.subject(semester, "Sieci");
    assert_eq!(a.sync(), Outcome::Sent);
    assert_eq!(b.sync(), Outcome::Same);
    b.subject(semester, "Grafika");
    assert_eq!(b.sync(), Outcome::Sent);
    assert_eq!(a.sync(), Outcome::Received { copy: None });

    // На третьому вже є свої дані.
    let c = Computer::new(&google, "C");
    c.semester("Інший");
    assert!(c.conflict().first);
}

#[test]
fn rival_that_was_first_wins() {
    let google = Google::start(0);
    let (a, _b, semester) = pair(&google);
    a.subject(semester, "Sieci");
    let rival = {
        let data = google.data.lock().unwrap();
        let mut manifest: serde_json::Value = serde_json::from_slice(&data.with_role("version")[0].body).unwrap();
        manifest["clock"]["B"] = json!(1);
        manifest["content"] = json!("інше");
        manifest["device"] = json!("B");
        manifest
    };
    google.data.lock().unwrap().race = Some(rival);
    assert_eq!(a.conflict().device, "B");
    assert_eq!(google.data.lock().unwrap().with_role("version").len(), 2, "своєї версії не лишилося");
    assert_eq!(a.subjects(), ["Bazy danych", "Sieci"]);
}

#[test]
fn drive_heals_and_does_not_grow() {
    let google = Google::start(0);
    let (a, b, semester) = pair(&google);
    for n in 0..8 {
        a.subject(semester, &format!("Предмет {n}"));
        assert_eq!(a.sync(), Outcome::Sent);
    }
    assert_eq!(google.data.lock().unwrap().with_role("version").len(), 5);
    // Хтось видалив файли просто на Drive.
    google.data.lock().unwrap().items.retain(|_, i| i.about["appProperties"]["lumenis"] != "file");
    assert!(b.attempt(None, false).is_err());
    assert_eq!(a.attempt(None, true).unwrap(), Outcome::Sent);
    assert_eq!(b.sync(), Outcome::Received { copy: None });
    assert_eq!(b.subjects(), a.subjects());
    // Видалили все: дані повертаються з комп'ютера.
    google.data.lock().unwrap().items.clear();
    assert_eq!(b.sync(), Outcome::Sent);
    assert_eq!(a.sync(), Outcome::Same);
    assert_eq!(b.files(), a.files());
}

#[test]
fn interrupted_replacement_is_finished_on_next_start() {
    let google = Google::start(0);
    let (a, b, semester) = pair(&google);
    a.subject(semester, "Sieci");
    a.write("Вкладення/нове.txt", b"new");
    a.sync();
    // Тека на місці нового файлу зупиняє заміну посередині.
    std::fs::create_dir_all(b.dir.join("Вкладення/нове.txt/x")).unwrap();
    assert!(b.attempt(None, false).is_err());
    assert_eq!(b.subjects(), ["Bazy danych"]);
    std::fs::remove_dir_all(b.dir.join("Вкладення/нове.txt")).unwrap();
    b.store().finish_sync().unwrap();
    assert_eq!(b.subjects(), a.subjects());
    assert_eq!(b.files(), a.files());
    assert_eq!(b.sync(), Outcome::Same);
}

#[test]
fn failures_leave_data_alone() {
    let google = Google::start(0);
    let (a, _b, semester) = pair(&google);
    a.subject(semester, "Sieci");
    google.data.lock().unwrap().broken = Some((403, json!({"error": {"errors": [{"reason": "storageQuotaExceeded"}]}})));
    assert!(matches!(a.attempt(None, false), Err(Fault::Other(text)) if text.contains("закінчилося місце")));
    google.data.lock().unwrap().broken = Some((503, json!({})));
    assert!(matches!(a.attempt(None, false), Err(Fault::Offline(_))));
    google.data.lock().unwrap().broken = None;
    let stranger = Drive::new(&Service::local(&google.url), "old");
    assert_eq!(stranger.email(), Err(Fault::SignedOut));
    let nowhere = Drive::new(&Service::local("http://127.0.0.1:1"), "key");
    assert!(matches!(nowhere.email(), Err(Fault::Offline(_))));

    // Дані з новішої версії Lumenis не чіпаємо.
    {
        let mut data = google.data.lock().unwrap();
        let item = data.items.values_mut().find(|i| i.about["appProperties"]["lumenis"] == "version").unwrap();
        let mut manifest: serde_json::Value = serde_json::from_slice(&item.body).unwrap();
        manifest["schema"] = json!(1000);
        manifest["clock"]["B"] = json!(1);
        let body = manifest.to_string().into_bytes();
        let mut newer = item.clone();
        newer.body = body;
        let id = item.about["id"].as_str().unwrap().to_string();
        newer.about["appProperties"]["parent"] = json!(id);
        newer.about["id"] = json!("id999999");
        newer.about["createdTime"] = json!("2026-12-29T00:00:00.000Z");
        data.items.insert("id999999".into(), newer);
    }
    assert!(matches!(a.attempt(None, false), Err(Fault::Other(text)) if text.contains("новішої версії")));
    assert_eq!(a.subjects(), ["Bazy danych", "Sieci"]);
}

#[test]
fn sign_in_through_the_browser() {
    let google = Google::start(0);
    let sign_in = SignIn::new(&Service::local(&google.url)).unwrap();
    let address = sign_in.address();
    let get = |url: &str| {
        let (host, path) = url.strip_prefix("http://").unwrap().split_once('/').map_or_else(
            || url.strip_prefix("http://").unwrap().split_once('?').map(|(h, q)| (h, format!("/?{q}"))).unwrap(),
            |(h, p)| (h, format!("/{p}")),
        );
        let mut stream = std::net::TcpStream::connect(host).unwrap();
        write!(stream, "GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
        let mut text = String::new();
        let _ = stream.read_to_string(&mut text);
        text
    };
    let waiting = std::thread::spawn(move || sign_in.wait("готово", &AtomicBool::new(false)));
    let answer = get(&address);
    let back = answer.lines().find_map(|l| l.strip_prefix("Location: ")).unwrap();
    // Чужа сторінка, яка не знає `state`, входу не завершить.
    let foreign = format!("{}?state=x&code=y", back.split('?').next().unwrap());
    assert!(get(&foreign).starts_with("HTTP/1.1 404"));
    assert!(get(back).ends_with("готово"));
    let key = waiting.join().unwrap().unwrap();
    assert_eq!(Drive::new(&Service::local(&google.url), &key).email().unwrap(), "student@example.com");

    let sign_in = SignIn::new(&Service::local(&google.url)).unwrap();
    assert!(sign_in.wait("", &AtomicBool::new(true)).is_err());
}
