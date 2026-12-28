//! Синхронізація з навчальною платформою. Правила живуть у `lumenis_core::moodle`,
//! а тут — ключ доступу й порядок кроків, під час яких база не заблокована.

use crate::{commands::text, store, App};
use chrono::{Datelike, Local, NaiveDateTime};
use keyring::Entry;
use lumenis_core::moodle::sync::Snapshot;
use lumenis_core::moodle::{guess_specialization, Client, Fault};
use lumenis_core::schedule;
use lumenis_core::store::{Choice, Moodle, Overview, RoomLink, ScheduleFile, SyncReport};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, TryLockError};
use tauri::State;

type Reply<T> = Result<T, String>;

/// Прочитане з платформи чекає тут, поки користувач переглядає зміни.
/// Замок заразом не дає двом синхронізаціям іти одночасно.
pub type Sync = Mutex<Option<Snapshot>>;

fn now() -> NaiveDateTime {
    Local::now().naive_local()
}

/// `None` — синхронізація вже триває.
pub fn free<'a>(app: &'a State<App>) -> Option<MutexGuard<'a, Option<Snapshot>>> {
    match app.moodle.try_lock() {
        Ok(guard) => Some(guard),
        Err(TryLockError::Poisoned(e)) => Some(e.into_inner()),
        Err(TryLockError::WouldBlock) => None,
    }
}

fn begin<'a>(app: &'a State<App>) -> Reply<MutexGuard<'a, Option<Snapshot>>> {
    free(app).ok_or_else(|| "Синхронізація вже триває. Спробуй за хвилину.".into())
}

/// Місце ключа доступу в системному сховищі паролів.
fn entry(moodle: &Moodle) -> Reply<Entry> {
    let user = format!("{}@{}", moodle.account.user_id, moodle.site);
    Entry::new("Lumenis", &user).map_err(locked)
}

fn locked(e: keyring::Error) -> String {
    format!("Системне сховище паролів недоступне: {e}")
}

fn connected(app: &State<App>) -> Reply<Moodle> {
    store(app).moodle().map_err(text)?.ok_or_else(|| "Спершу підключи платформу в Налаштуваннях.".into())
}

fn client(app: &State<App>, moodle: &Moodle) -> Reply<Client> {
    let token = match entry(moodle)?.get_password() {
        Ok(token) => token,
        // Дані перенесли на інший комп'ютер, а ключ лишився на старому.
        Err(keyring::Error::NoEntry) => return Err(fault(app, Fault::SignedOut)),
        Err(e) => return Err(locked(e)),
    };
    Client::new(&moodle.site, &token).map_err(|e| e.to_string())
}

/// Текст помилки. Якщо ключ більше не діє, Налаштування запропонують увійти знову.
fn fault(app: &State<App>, fault: Fault) -> String {
    if fault == Fault::SignedOut {
        let mut store = store(app);
        if let Ok(Some(moodle)) = store.moodle() {
            let _ = store.save_moodle(Some(&Moodle { signed_out: true, ..moodle }));
        }
    }
    fault.to_string()
}

/// Порожня папка для завантаженого.
fn downloads(name: &str) -> Reply<PathBuf> {
    let cache = dirs::cache_dir().ok_or("Не знайдено папку для тимчасових файлів.")?;
    let dir = cache.join("app.lumenis.desktop/moodle").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    Ok(dir)
}

#[tauri::command]
pub fn moodle_status(app: State<App>) -> Reply<Option<Moodle>> {
    store(&app).moodle().map_err(text)
}

/// Міняє логін і пароль на ключ доступу. Пароль ніде не зберігається.
#[tauri::command(async)]
pub fn moodle_connect(app: State<App>, site: String, login: String, password: String) -> Reply<()> {
    let mut snapshot = begin(&app)?;
    let plain = |e: Fault| e.to_string();
    let token = Client::sign_in(&site, &login, &password).map_err(plain)?;
    let client = Client::new(&site, &token).map_err(plain)?;
    let account = client.account().map_err(plain)?;
    let old = store(&app).moodle().map_err(text)?.filter(|m| m.site == client.site() && m.account.user_id == account.user_id);
    let moodle = Moodle {
        site: client.site().into(),
        account,
        auto: old.as_ref().is_none_or(|m| m.auto),
        confirmed: old.as_ref().is_some_and(|m| m.confirmed),
        checked: old.as_ref().and_then(|m| m.checked),
        signed_out: false,
        schedules: old.map(|m| m.schedules).unwrap_or_default(),
    };
    entry(&moodle)?.set_password(&token).map_err(locked)?;
    store(&app).save_moodle(Some(&moodle)).map_err(text)?;
    *snapshot = None;
    Ok(())
}

#[tauri::command(async)]
pub fn moodle_disconnect(app: State<App>) -> Reply<()> {
    let mut snapshot = begin(&app)?;
    match entry(&connected(&app)?)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => {}
        Err(e) => return Err(locked(e)),
    }
    *snapshot = None;
    store(&app).save_moodle(None).map_err(text)
}

#[tauri::command]
pub fn moodle_set_auto(app: State<App>, auto: bool) -> Reply<()> {
    let moodle = connected(&app)?;
    store(&app).save_moodle(Some(&Moodle { auto, ..moodle })).map_err(text)
}

fn read(app: &State<App>, client: &Client, moodle: &Moodle, semester: i64, search: bool) -> Reply<Snapshot> {
    let courses = client.courses(moodle.account.user_id).map_err(|e| fault(app, e))?;
    let ask = store(app).moodle_ask(semester, &courses, search).map_err(text)?;
    client.snapshot(courses, ask, &downloads("schedule")?).map_err(|e| fault(app, e))
}

fn write(app: &State<App>, client: &Client, snapshot: &Snapshot, choice: &Choice) -> Reply<SyncReport> {
    let files = store(app).moodle_files(snapshot, choice, now()).map_err(text)?;
    let fetched = client.fetch(&files, &downloads("files")?).map_err(|e| fault(app, e))?;
    let report = store(app).moodle_write(snapshot, choice, fetched, now()).map_err(text);
    // У базі вже є свої копії.
    let _ = downloads("files");
    report
}

/// Читає платформу й показує, що зміниться. `declined` — разом із відхиленим раніше.
#[tauri::command(async)]
pub fn moodle_check(app: State<App>, semester: i64, declined: bool) -> Reply<Overview> {
    let mut saved = begin(&app)?;
    let moodle = connected(&app)?;
    let client = client(&app, &moodle)?;
    let snapshot = Snapshot { declined, ..read(&app, &client, &moodle, semester, true)? };
    let overview = store(&app).moodle_overview(&snapshot, now()).map_err(text)?;
    *saved = Some(snapshot);
    Ok(overview)
}

const EXPIRED: &str = "Спершу перевір платформу ще раз.";

/// Звіряє предмет з іншим курсом або ні з яким.
#[tauri::command(async)]
pub fn moodle_link(app: State<App>, subject: i64, course: Option<i64>) -> Reply<Overview> {
    let mut saved = begin(&app)?;
    let snapshot = saved.as_mut().ok_or(EXPIRED)?;
    if let Some(course) = course {
        let client = client(&app, &connected(&app)?)?;
        client.load(snapshot, &[course], &Default::default()).map_err(|e| fault(&app, e))?;
    }
    let mut store = store(&app);
    store.link_course(subject, course).map_err(text)?;
    store.moodle_overview(snapshot, now()).map_err(text)
}

#[derive(Serialize)]
pub struct PickedSchedule {
    path: PathBuf,
    /// Спеціалізація, на яку вказують назви курсів користувача.
    specialization: Option<String>,
}

/// Завантажує вибраний розклад для першого імпорту й далі стежить за цим файлом.
#[tauri::command(async)]
pub fn moodle_schedule(app: State<App>, course: i64, name: String) -> Reply<PickedSchedule> {
    let saved = begin(&app)?;
    let snapshot = saved.as_ref().ok_or(EXPIRED)?;
    let found = snapshot.schedules.iter().find(|s| s.course == course && s.name == name).ok_or(EXPIRED)?;
    let client = client(&app, &connected(&app)?)?;
    let path = client.download(&found.file, &downloads("schedule")?).map_err(|e| fault(&app, e))?;
    // Версію не записуємо: вікно імпорту ще можуть закрити без змін.
    let file = ScheduleFile { course, name, changed: 0 };
    store(&app).remember_schedule(snapshot.semester, file).map_err(text)?;
    // Якщо файл не читається, про це скаже вікно імпорту.
    let options = schedule::read(&path, None, now().year()).map(|s| s.specializations).unwrap_or_default();
    let specialization = guess_specialization(&options, &snapshot.courses).map(String::from);
    Ok(PickedSchedule { path, specialization })
}

/// Куди заходити на заняття просто зараз. Курс перечитується, бо кімнату часто створюють
/// за кілька хвилин до початку; без інтернету вистачить уже відомих.
#[tauri::command(async)]
pub fn moodle_room(app: State<App>, event: i64) -> Reply<Option<RoomLink>> {
    let known = |app: &State<App>| store(app).event_rooms(event, now()).map_err(text);
    let moodle = store(&app).moodle().map_err(text)?.filter(|m| !m.signed_out);
    let place = store(&app).event_course(event).map_err(text)?;
    let (Some(moodle), Some((subject, course))) = (moodle, place) else { return Ok(known(&app)?.into_iter().next()) };
    let Ok(client) = client(&app, &moodle).map(Client::hurry) else { return Ok(known(&app)?.into_iter().next()) };
    if let Ok(course) = client.course(course) {
        store(&app).save_rooms(subject, &course).map_err(text)?;
    }
    let rooms = known(&app)?;
    // З кількох кімнат того самого дня краща та, куди вже пускають.
    let dated: Vec<_> = rooms.iter().filter(|r| r.dated).collect();
    if dated.len() > 1 {
        let closed = |room: &RoomLink| room.module.and_then(|id| client.is_open(id)) == Some(false);
        if let Some(open) = dated.into_iter().find(|r| !closed(r)) {
            return Ok(Some(open.clone()));
        }
    }
    Ok(rooms.into_iter().next())
}

#[tauri::command(async)]
pub fn moodle_apply(app: State<App>, choice: Choice) -> Reply<SyncReport> {
    let mut saved = begin(&app)?;
    let snapshot = saved.as_ref().ok_or(EXPIRED)?;
    let client = client(&app, &connected(&app)?)?;
    let report = write(&app, &client, snapshot, &choice)?;
    *saved = None;
    Ok(report)
}

#[derive(Serialize)]
pub struct AutoReport {
    report: SyncReport,
    /// Скільки змін чекає на рішення користувача.
    waiting: usize,
}

/// Синхронізація без участі користувача. `None` — вимкнена, ще не підтверджена або вже триває.
#[tauri::command(async)]
pub fn moodle_auto(app: State<App>, semester: i64) -> Reply<Option<AutoReport>> {
    let Some(mut saved) = free(&app) else { return Ok(None) };
    let ready = |m: &Moodle| m.auto && m.confirmed && !m.signed_out;
    let Some(moodle) = store(&app).moodle().map_err(text)?.filter(ready) else { return Ok(None) };
    let client = client(&app, &moodle)?;
    let snapshot = read(&app, &client, &moodle, semester, false)?;
    let report = write(&app, &client, &snapshot, &Choice::Suggested)?;
    let waiting = store(&app).moodle_overview(&snapshot, now()).map_err(text)?.waiting();
    // Зміни, які користувач саме переглядає, тепер застаріли.
    *saved = None;
    Ok(Some(AutoReport { report, waiting }))
}
