#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod background;
mod commands;
mod drive;
mod moodle;
mod notifications;
mod office;
mod settings;
mod share;
mod timer;
mod update;

use lumenis_core::store::{Store, Timer};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use tauri::{AppHandle, Emitter, Manager, RunEvent, State};

pub struct App {
    pub store: Mutex<Store>,
    pub data_dir: PathBuf,
    /// Завдання зі сповіщення, яке інтерфейс ще не відкрив.
    pub opened: Mutex<Option<i64>>,
    pub timer: Mutex<Option<Timer>>,
    pub moodle: moodle::Sync,
    pub drive: drive::Work,
    pub updates: update::Updates,
}

pub fn store<'a>(app: &'a State<App>) -> MutexGuard<'a, Store> {
    app.store.lock().unwrap_or_else(|e| e.into_inner())
}

/// Показує вікно й просить інтерфейс відкрити завдання.
fn show(app: &AppHandle, task: Option<i64>) {
    if let Some(window) = app.get_webview_window("main") {
        // Під час закриття вікно ховається раніше, ніж закінчиться синхронізація.
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
    if let (Some(task), Some(state)) = (task, app.try_state::<App>()) {
        *state.opened.lock().unwrap_or_else(|e| e.into_inner()) = Some(task);
        let _ = app.emit("open-task", ());
    }
}

/// `lumenis --task 12` відкриває завдання: так робить клік на сповіщенні.
fn task_argument(args: &[String]) -> Option<i64> {
    let flag = args.iter().position(|a| a == "--task")?;
    args.get(flag + 1)?.parse().ok()
}

fn open(data_dir: &Path) -> lumenis_core::Result<Store> {
    let database = data_dir.join("lumenis.db");
    // Вибрана папка може бути на від'єднаному диску. Порожня база замість неї налякала б.
    if settings::chosen_dir().as_deref() == Some(data_dir) && !database.exists() {
        return Err(lumenis_core::Error::new(
            "У вибраній папці немає даних. Якщо вона на іншому диску, під'єднай його й запусти Lumenis знову.",
        ));
    }
    let mut store = Store::open(&database)?;
    // Синхронізацію могло перервати вимкнення комп'ютера.
    store.finish_sync()?;
    Ok(store)
}

/// Помилка, з якою працювати далі не можна. Системні вікна вибору файлів показує портал, але
/// повідомлень він не вміє, а `zenity` є не всюди.
#[cfg(target_os = "linux")]
fn show_failure(title: &str, text: &str) {
    use gtk::prelude::*;
    let dialog = gtk::MessageDialog::new(
        None::<&gtk::Window>,
        gtk::DialogFlags::empty(),
        gtk::MessageType::Error,
        gtk::ButtonsType::Close,
        title,
    );
    dialog.set_title("Lumenis");
    dialog.set_secondary_text(Some(text));
    dialog.connect_response(|_, _| std::process::exit(1));
    dialog.show_all();
}

#[cfg(not(target_os = "linux"))]
fn show_failure(title: &str, text: &str) {
    eprintln!("{title}\n{text}");
    std::process::exit(1);
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--background") {
        return background::run();
    }
    let task = task_argument(&args);

    tauri::Builder::default()
        // Друге вікно з тими самими даними не потрібне: показуємо те, що вже відкрите.
        .plugin(tauri_plugin_single_instance::init(|app, args, _| show(app, task_argument(&args))))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(move |app| {
            let lang = settings::language();
            lang.set_current();
            let data_dir = settings::data_dir()?;
            match open(&data_dir) {
                Ok(store) => {
                    // Зображення в нотатках показуються просто з папки даних.
                    app.asset_protocol_scope().allow_directory(data_dir.join("Вкладення"), false)?;
                    // Пошкоджений запис таймера не повинен заважати відкрити дані.
                    let timer = store.saved_timer().unwrap_or_default();
                    app.manage(App {
                        store: Mutex::new(store),
                        data_dir,
                        opened: Mutex::new(task),
                        timer: Mutex::new(timer),
                        moodle: Default::default(),
                        drive: Default::default(),
                        updates: Default::default(),
                    });
                    let handle = app.handle().clone();
                    std::thread::spawn(move || timer::watch(&handle));
                    let handle = app.handle().clone();
                    std::thread::spawn(move || notifications::watch(move |task| show(&handle, Some(task)), || true));
                    background::ensure_running();
                }
                Err(e) => {
                    let folder = lang.pick("Папка даних", "Data folder", "Folder danych");
                    let title = lang.pick(
                        "Lumenis не може відкрити дані",
                        "Lumenis cannot open its data",
                        "Lumenis nie może otworzyć danych",
                    );
                    show_failure(title, &format!("{e}\n\n{folder}: {}", data_dir.display()));
                }
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::set_language,
            commands::semesters,
            commands::create_semester,
            commands::update_semester,
            commands::activate_semester,
            commands::delete_semester,
            commands::subjects,
            commands::create_subject,
            commands::update_subject,
            commands::pin_subject,
            commands::order_subjects,
            commands::activity,
            commands::delete_subject,
            commands::events,
            commands::create_event,
            commands::update_event,
            commands::delete_event,
            commands::preview_import,
            commands::apply_import,
            commands::topics,
            commands::create_topic,
            commands::update_topic,
            commands::set_topic_done,
            commands::delete_topic,
            commands::page,
            commands::save_page,
            commands::template,
            commands::save_template,
            commands::topic_files,
            commands::add_files,
            commands::add_link,
            commands::set_file_task,
            commands::delete_file,
            commands::tasks,
            commands::create_task,
            commands::update_task,
            commands::set_task_done,
            commands::delete_task,
            commands::set_subtask_done,
            commands::grades,
            commands::create_grade,
            commands::update_grade,
            commands::delete_grade,
            moodle::moodle_status,
            moodle::moodle_connect,
            moodle::moodle_disconnect,
            moodle::moodle_set_auto,
            moodle::moodle_check,
            moodle::moodle_link,
            moodle::moodle_schedule,
            moodle::moodle_apply,
            moodle::moodle_auto,
            drive::drive_status,
            drive::drive_connect,
            drive::drive_cancel,
            drive::drive_disconnect,
            drive::drive_sync,
            moodle::moodle_room,
            timer::timer,
            timer::start_timer,
            timer::pause_timer,
            timer::resume_timer,
            timer::describe_timer,
            timer::stop_timer,
            commands::sessions,
            commands::update_session,
            commands::delete_session,
            commands::study,
            commands::save_study,
            commands::reminders,
            commands::mark_reminders_seen,
            commands::remind_time,
            commands::background_enabled,
            commands::set_background,
            commands::opened_task,
            commands::move_data,
            commands::export_data,
            commands::inspect_backup,
            commands::restore_data,
            commands::add_task_files,
            commands::add_task_link,
            commands::delete_task_file,
            commands::notes,
            commands::create_note,
            commands::update_note,
            commands::delete_note,
            commands::note_text,
            commands::save_note,
            commands::attach,
            commands::link_targets,
            commands::search,
            commands::open_data_folder,
            commands::open_file,
            commands::read_file,
            commands::subject_files,
            commands::save_subject_files,
            commands::save_file,
            commands::share_ways,
            commands::share_files,
            commands::open_topic_folder,
            commands::open_url,
            update::check_update,
            update::install_update,
        ])
        .build(tauri::generate_context!())
        .expect("не вдалося запустити Lumenis")
        .run(|app, event| {
            if let (RunEvent::Exit, Some(state)) = (event, app.try_state::<App>()) {
                if let Err(e) = timer::checkpoint(&state) {
                    eprintln!("Таймер: {e}");
                }
            }
        });
}
