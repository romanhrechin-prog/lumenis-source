//! Синхронізація між комп'ютерами. Правила живуть у `lumenis_core::drive`, а тут — вхід,
//! ключ доступу й те, що стосується лише цього комп'ютера.

use crate::{commands::text, moodle, settings, store, timer, App};
use chrono::Utc;
use keyring::Entry;
use lumenis_core::drive::client::random;
use lumenis_core::drive::sync::Sync as Exchange;
use lumenis_core::drive::{Conflict, Device, Drive, Fault, Outcome, Service, Side, SignIn};
use lumenis_core::lang::Lang;
use lumenis_core::store::About;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, TryLockError};
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_opener::OpenerExt;

type Reply<T> = Result<T, String>;

/// Дані реєстрації Lumenis у Google. Їх дає середовище збірки; без них розділу немає.
const CLIENT: (Option<&str>, Option<&str>) = (option_env!("GOOGLE_CLIENT_ID"), option_env!("GOOGLE_CLIENT_SECRET"));

#[derive(Default)]
pub struct Work {
    /// Не дає двом синхронізаціям іти одночасно.
    busy: Mutex<()>,
    cancelled: AtomicBool,
}

/// Запис у `~/.config/app.lumenis.desktop/drive.json`: він не повинен потрапити на інший
/// комп'ютер разом із даними.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Account {
    /// Ім'я цього комп'ютера у версіях на Drive. Лишається й після виходу.
    device: String,
    email: Option<String>,
    signed_out: bool,
    /// Коли дані востаннє збігалися з Drive, секунди Unix.
    synced: Option<i64>,
}

#[derive(Serialize)]
pub struct Status {
    available: bool,
    email: Option<String>,
    signed_out: bool,
    synced: Option<i64>,
}

fn service() -> Option<Service> {
    if cfg!(debug_assertions) {
        // Пробний сервер: cargo run -p lumenis-core --example google
        if let Ok(address) = std::env::var("LUMENIS_GOOGLE") {
            return Some(Service::local(&address));
        }
    }
    match CLIENT {
        (Some(id), Some(secret)) if !id.is_empty() && !secret.is_empty() => Some(Service::google(id, secret)),
        _ => None,
    }
}

fn required() -> Reply<Service> {
    service().ok_or_else(|| "У цій збірці Lumenis немає синхронізації.".into())
}

fn file() -> std::io::Result<PathBuf> {
    Ok(settings::config_dir()?.join("drive.json"))
}

fn account() -> Account {
    let saved = file().and_then(std::fs::read).ok();
    saved.and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default()
}

fn save(account: &Account) -> Reply<()> {
    let write = || -> std::io::Result<()> {
        let path = file()?;
        std::fs::create_dir_all(settings::config_dir()?)?;
        let temporary = path.with_extension("tmp");
        std::fs::write(&temporary, serde_json::to_vec(account)?)?;
        std::fs::rename(temporary, path)
    };
    write().map_err(|e| format!("Не вдалося запам'ятати стан синхронізації: {e}"))
}

fn device_name() -> String {
    let name = std::fs::read_to_string("/proc/sys/kernel/hostname").ok().or_else(|| std::env::var("COMPUTERNAME").ok());
    let name = name.unwrap_or_default().trim().to_string();
    if name.is_empty() { "Lumenis".into() } else { name }
}

fn entry() -> Reply<Entry> {
    Entry::new("Lumenis", "google-drive").map_err(locked)
}

fn locked(e: keyring::Error) -> String {
    format!("Системне сховище паролів недоступне: {e}")
}

fn free(work: &Work) -> Option<MutexGuard<'_, ()>> {
    match work.busy.try_lock() {
        Ok(guard) => Some(guard),
        Err(TryLockError::Poisoned(e)) => Some(e.into_inner()),
        Err(TryLockError::WouldBlock) => None,
    }
}

/// Поки цей замок узято, дані не синхронізуються.
pub fn pause(work: &Work) -> Reply<MutexGuard<'_, ()>> {
    free(work).ok_or_else(|| "Синхронізація вже триває. Спробуй за хвилину.".into())
}

#[tauri::command]
pub fn drive_status() -> Status {
    let Account { email, signed_out, synced, .. } = account();
    Status { available: service().is_some(), email, signed_out, synced }
}

/// Відкриває у браузері вхід Google й чекає на нього.
#[tauri::command(async)]
pub fn drive_connect(handle: AppHandle, app: State<App>) -> Reply<()> {
    let _busy = pause(&app.drive)?;
    app.drive.cancelled.store(false, Ordering::Relaxed);
    let service = required()?;
    let plain = |e: Fault| e.to_string();
    let sign_in = SignIn::new(&service).map_err(plain)?;
    let opened = handle.opener().open_url(sign_in.address(), None::<&str>);
    opened.map_err(|e| format!("Не вдалося відкрити посилання: {e}"))?;
    let key = sign_in.wait(&finished_page(), &app.drive.cancelled).map_err(plain)?;
    let email = Drive::new(&service, &key).email().map_err(plain)?;
    entry()?.set_password(&key).map_err(locked)?;
    let old = account();
    let same = old.email.as_ref() == Some(&email);
    let device = if old.device.is_empty() { random() } else { old.device };
    save(&Account { device, email: Some(email), signed_out: false, synced: old.synced.filter(|_| same) })
}

#[tauri::command]
pub fn drive_cancel(app: State<App>) {
    app.drive.cancelled.store(true, Ordering::Relaxed);
}

/// Забуває ключ доступу. Дані лишаються і тут, і на Drive, а інші комп'ютери працюють далі.
#[tauri::command(async)]
pub fn drive_disconnect(app: State<App>) -> Reply<()> {
    let _busy = pause(&app.drive)?;
    match entry()?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => {}
        Err(e) => return Err(locked(e)),
    }
    save(&Account { email: None, signed_out: false, synced: None, ..account() })
}

#[derive(Deserialize)]
pub struct Choice {
    side: Side,
    version: String,
}

/// Чим закінчилася синхронізація, у вигляді, зручному для вікна.
#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Report {
    /// Вимкнена або вже триває.
    Skipped,
    Offline,
    Done { received: bool, copy: Option<PathBuf> },
    Conflict { conflict: Conflict },
}

/// `thorough` — перевірити й те, чи цілі всі файли на Drive.
#[tauri::command(async)]
pub fn drive_sync(handle: AppHandle, app: State<App>, choice: Option<Choice>, thorough: bool) -> Reply<Report> {
    let account = account();
    let (Some(service), Some(_), false) = (service(), &account.email, account.signed_out) else {
        return Ok(Report::Skipped);
    };
    // Платформа пише за номерами предметів, а отримані дані можуть їх змінити.
    let (Some(_busy), Some(mut platform)) = (free(&app.drive), moodle::free(&app)) else {
        return Ok(Report::Skipped);
    };
    let key = match entry()?.get_password() {
        Ok(key) => key,
        Err(keyring::Error::NoEntry) => {
            save(&Account { signed_out: true, ..account })?;
            return Err(Fault::SignedOut.to_string());
        }
        Err(e) => return Err(locked(e)),
    };
    let exchange = Exchange {
        drive: &Drive::new(&service, &key),
        store: &app.store,
        device: &Device { id: account.device.clone(), name: device_name() },
        thorough,
        progress: &|progress| {
            let _ = handle.emit("drive-progress", progress);
        },
    };
    let outcome = match exchange.run(choice.as_ref().map(|c| (c.side, c.version.as_str()))) {
        Ok(Outcome::Conflict(conflict)) => return Ok(Report::Conflict { conflict }),
        Ok(outcome) => outcome,
        Err(Fault::Offline(_)) => return Ok(Report::Offline),
        Err(Fault::SignedOut) => {
            save(&Account { signed_out: true, ..account })?;
            return Err(Fault::SignedOut.to_string());
        }
        Err(e) => return Err(e.to_string()),
    };
    save(&Account { synced: Some(Utc::now().timestamp()), ..account })?;
    Ok(match outcome {
        Outcome::Received { copy } => {
            *platform = None;
            check_timer(&app)?;
            Report::Done { received: true, copy }
        }
        Outcome::Kept { copy } => Report::Done { received: false, copy: Some(copy) },
        _ => Report::Done { received: false, copy: None },
    })
}

/// Таймер цього комп'ютера йде далі, але його предмет чи завдання могли видалити на іншому.
fn check_timer(app: &State<App>) -> Reply<()> {
    let mut slot = timer::lock(app);
    let Some(timer) = slot.as_mut() else { return Ok(()) };
    let mut store = store(app);
    let semesters = store.semesters().map_err(text)?;
    if !semesters.iter().any(|s| s.id == timer.semester_id) {
        *slot = None;
        return store.save_timer(None, lumenis_core::store::Moment::now()).map_err(text);
    }
    let missing = match timer.about.subject_id {
        Some(id) => store.subject_name(id).map_err(text)?.is_none(),
        None => false,
    };
    if missing || store.check_about(&timer.about).is_err() {
        timer.about = About { subject_id: None, task_id: None, note: timer.about.note.clone() };
    }
    Ok(())
}

fn finished_page() -> String {
    let (title, body) = Lang::current().pick(
        ("Готово", "Можна закрити цю сторінку й повернутися до Lumenis."),
        ("All set", "You can close this page and return to Lumenis."),
        ("Gotowe", "Możesz zamknąć tę stronę i wrócić do Lumenis."),
    );
    format!(
        "<!doctype html><meta charset=\"utf-8\"><title>Lumenis</title>\
         <body style=\"margin:0;display:grid;place-content:center;height:100vh;text-align:center;\
         background:#09090b;color:#fafafa;font:18px/1.5 system-ui\"><h1 style=\"margin:0\">{title}</h1><p>{body}</p>"
    )
}
