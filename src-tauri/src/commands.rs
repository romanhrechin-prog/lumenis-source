//! Тонкий місток між інтерфейсом і `lumenis-core`. Логіки тут немає.

use crate::{background, drive, office, settings, share, store, timer, update, App};
use chrono::{Local, NaiveDate, NaiveDateTime};
use lumenis_core::lang::Lang;
use lumenis_core::store::{
    inspect, remind_at, save_copy, unpack, web_address, About, ActiveDay, Backup, Collected, Event, EventInput, Grade, GradeInput, Hit, ImportRequest, LinkTarget, Note, NoteInput, PageSave,
    Preview, Reminder, Role, Semester, SemesterInput, Session, Study, Subject, SubjectFile, SubjectInput, Summary,
    Store, Task, TaskInput, Topic, TopicFile, TopicInput,
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tauri::{ipc::Response, AppHandle, State};
use tauri_plugin_opener::OpenerExt;

pub type Reply<T> = Result<T, String>;

pub fn text(e: lumenis_core::Error) -> String {
    e.to_string()
}

#[derive(Serialize)]
pub struct AppInfo {
    version: String,
    data_dir: String,
    /// Папку задано змінною середовища, тож у Налаштуваннях її не змінити.
    data_dir_fixed: bool,
    /// Чи вміє ця збірка оновлюватися сама.
    updates: bool,
}

#[tauri::command]
pub fn app_info(handle: AppHandle, app: State<App>) -> AppInfo {
    AppInfo {
        version: handle.package_info().version.to_string(),
        data_dir: app.data_dir.display().to_string(),
        data_dir_fixed: settings::fixed_dir().is_some(),
        updates: update::supported(),
    }
}

/// Мова сповіщень і нових сторінок. Інтерфейс повторює її під час кожного запуску.
#[tauri::command]
pub fn set_language(code: &str) -> Reply<()> {
    let lang = Lang::from_code(code);
    lang.set_current();
    if lang == settings::language() {
        return Ok(());
    }
    settings::save_language(lang).map_err(|e| format!("Не вдалося запам'ятати мову: {e}"))?;
    // Назва запису в автозапуску теж має бути новою мовою.
    if background::enabled() {
        background::set_enabled(true)?;
    }
    Ok(())
}

/// Копіює дані в нову папку й перезапускає застосунок уже з нею.
#[tauri::command(async)]
pub fn move_data(handle: AppHandle, app: State<App>, target: PathBuf) -> Reply<()> {
    let _sync = drive::pause(&app.drive)?;
    timer::checkpoint(&app)?;
    store(&app).relocate(&target).map_err(text)?;
    settings::save_data_dir(&target)?;
    handle.restart()
}

/// Зберігає резервну копію. База відкривається окремо, щоб вікно тим часом не завмирало.
#[tauri::command(async)]
pub fn export_data(app: State<App>, target: PathBuf) -> Reply<Backup> {
    timer::checkpoint(&app)?;
    let store = Store::open_current(&app.data_dir.join("lumenis.db")).map_err(text)?;
    store.ok_or("Не знайдено базу даних.")?.export(&target).map_err(text)
}

#[tauri::command(async)]
pub fn inspect_backup(path: PathBuf) -> Reply<Backup> {
    inspect(&path).map_err(text)
}

/// Замінює дані на резервну копію й перезапускає застосунок.
#[tauri::command(async)]
pub fn restore_data(handle: AppHandle, app: State<App>, path: PathBuf) -> Reply<()> {
    let _sync = drive::pause(&app.drive)?;
    let copy = unpack(&path, &app.data_dir).map_err(text)?;
    timer::checkpoint(&app)?;
    {
        // Нинішній таймер належить старим даним, тож у відновлені його не записуємо.
        let mut timer = timer::lock(&app);
        store(&app).restore(copy).map_err(text)?;
        *timer = None;
    }
    handle.restart()
}

#[tauri::command]
pub fn semesters(app: State<App>) -> Reply<Vec<Semester>> {
    store(&app).semesters().map_err(text)
}

#[tauri::command]
pub fn create_semester(app: State<App>, input: SemesterInput) -> Reply<i64> {
    store(&app).create_semester(&input).map_err(text)
}

#[tauri::command]
pub fn update_semester(app: State<App>, id: i64, input: SemesterInput) -> Reply<()> {
    store(&app).update_semester(id, &input).map_err(text)
}

#[tauri::command]
pub fn activate_semester(app: State<App>, id: i64) -> Reply<()> {
    store(&app).activate_semester(id).map_err(text)
}

#[tauri::command]
pub fn delete_semester(app: State<App>, id: i64) -> Reply<()> {
    store(&app).delete_semester(id).map_err(text)
}

#[tauri::command]
pub fn subjects(app: State<App>, semester: i64) -> Reply<Vec<Subject>> {
    store(&app).subjects(semester).map_err(text)
}

#[tauri::command]
pub fn create_subject(app: State<App>, semester: i64, input: SubjectInput) -> Reply<i64> {
    store(&app).create_subject(semester, &input).map_err(text)
}

#[tauri::command]
pub fn update_subject(app: State<App>, id: i64, input: SubjectInput) -> Reply<()> {
    store(&app).update_subject(id, &input).map_err(text)
}

#[tauri::command]
pub fn pin_subject(app: State<App>, id: i64, pinned: bool) -> Reply<()> {
    store(&app).pin_subject(id, pinned).map_err(text)
}

#[tauri::command]
pub fn order_subjects(app: State<App>, ids: Vec<i64>) -> Reply<()> {
    store(&app).order_subjects(&ids).map_err(text)
}

#[tauri::command]
pub fn activity(app: State<App>, from: NaiveDate, to: NaiveDate) -> Reply<Vec<ActiveDay>> {
    store(&app).activity(from, to).map_err(text)
}

#[tauri::command]
pub fn delete_subject(app: State<App>, id: i64) -> Reply<()> {
    store(&app).delete_subject(id).map_err(text)
}

#[tauri::command]
pub fn events(
    app: State<App>,
    semester: i64,
    from: NaiveDate,
    to: NaiveDate,
) -> Reply<Vec<Event>> {
    store(&app).events(semester, from, to).map_err(text)
}

#[tauri::command]
pub fn create_event(app: State<App>, semester: i64, input: EventInput) -> Reply<i64> {
    store(&app).create_event(semester, input).map_err(text)
}

#[tauri::command]
pub fn update_event(app: State<App>, id: i64, input: EventInput) -> Reply<()> {
    store(&app).update_event(id, input).map_err(text)
}

#[tauri::command]
pub fn delete_event(app: State<App>, id: i64) -> Reply<()> {
    store(&app).delete_event(id).map_err(text)
}

#[tauri::command]
pub fn preview_import(app: State<App>, semester: i64, request: ImportRequest) -> Reply<Preview> {
    store(&app).preview_import(semester, &request).map_err(text)
}

#[tauri::command]
pub fn apply_import(
    app: State<App>,
    semester: i64,
    request: ImportRequest,
    create_subjects: bool,
) -> Reply<Summary> {
    store(&app)
        .apply_import(semester, &request, create_subjects)
        .map_err(text)
}

#[tauri::command]
pub fn topics(app: State<App>, subject: i64) -> Reply<Vec<Topic>> {
    store(&app).topics(subject).map_err(text)
}

#[tauri::command]
pub fn create_topic(app: State<App>, subject: i64, input: TopicInput) -> Reply<i64> {
    store(&app).create_topic(subject, &input).map_err(text)
}

#[tauri::command]
pub fn update_topic(app: State<App>, id: i64, input: TopicInput) -> Reply<()> {
    store(&app).update_topic(id, &input).map_err(text)
}

#[tauri::command]
pub fn set_topic_done(app: State<App>, id: i64, done: bool) -> Reply<()> {
    store(&app).set_topic_done(id, done).map_err(text)
}

#[tauri::command]
pub fn delete_topic(app: State<App>, id: i64) -> Reply<()> {
    store(&app).delete_topic(id).map_err(text)
}

#[tauri::command]
pub fn page(app: State<App>, topic: i64) -> Reply<String> {
    store(&app).page(topic).map_err(text)
}

#[tauri::command]
pub fn save_page(
    app: State<App>,
    topic: i64,
    text: String,
    base: String,
) -> Reply<PageSave> {
    store(&app).save_page(topic, &text, &base).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn template(app: State<App>) -> Reply<String> {
    store(&app).template().map_err(text)
}

#[tauri::command]
pub fn save_template(app: State<App>, text: String) -> Reply<()> {
    store(&app).save_template(&text).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn topic_files(app: State<App>, topic: i64) -> Reply<Vec<TopicFile>> {
    store(&app).topic_files(topic).map_err(text)
}

// Копіювання великих файлів не повинно зупиняти вікно, тому `async`.
#[tauri::command(async)]
pub fn add_files(
    app: State<App>,
    topic: i64,
    role: Role,
    task: Option<i64>,
    paths: Vec<PathBuf>,
) -> Reply<()> {
    store(&app).add_files(topic, role, task, &paths).map_err(text)
}

#[tauri::command]
pub fn add_link(app: State<App>, topic: i64, url: String, name: String) -> Reply<()> {
    store(&app).add_link(topic, &url, &name).map_err(text)
}

#[tauri::command]
pub fn set_file_task(app: State<App>, id: i64, task: Option<i64>) -> Reply<()> {
    store(&app).set_file_task(id, task).map_err(text)
}

#[tauri::command]
pub fn delete_file(app: State<App>, id: i64) -> Reply<()> {
    store(&app).delete_file(id).map_err(text)
}

#[tauri::command]
pub fn tasks(app: State<App>, semester: i64) -> Reply<Vec<Task>> {
    store(&app).tasks(semester).map_err(text)
}

#[tauri::command]
pub fn create_task(app: State<App>, subject: i64, input: TaskInput) -> Reply<i64> {
    store(&app).create_task(subject, &input).map_err(text)
}

#[tauri::command]
pub fn update_task(app: State<App>, id: i64, input: TaskInput) -> Reply<()> {
    store(&app).update_task(id, &input).map_err(text)
}

#[tauri::command]
pub fn set_task_done(app: State<App>, id: i64, done: bool) -> Reply<()> {
    store(&app).set_task_done(id, done).map_err(text)
}

#[tauri::command]
pub fn delete_task(app: State<App>, id: i64) -> Reply<()> {
    store(&app).delete_task(id).map_err(text)
}

#[tauri::command]
pub fn set_subtask_done(app: State<App>, id: i64, done: bool) -> Reply<()> {
    store(&app).set_subtask_done(id, done).map_err(text)
}

#[tauri::command]
pub fn grades(app: State<App>, semester: i64) -> Reply<Vec<Grade>> {
    store(&app).grades(semester).map_err(text)
}

#[tauri::command]
pub fn create_grade(app: State<App>, subject: i64, input: GradeInput) -> Reply<i64> {
    store(&app).create_grade(subject, &input).map_err(text)
}

#[tauri::command]
pub fn update_grade(app: State<App>, id: i64, input: GradeInput) -> Reply<()> {
    store(&app).update_grade(id, &input).map_err(text)
}

#[tauri::command]
pub fn delete_grade(app: State<App>, id: i64) -> Reply<()> {
    store(&app).delete_grade(id).map_err(text)
}

#[tauri::command]
pub fn sessions(app: State<App>, semester: i64) -> Reply<Vec<Session>> {
    store(&app).sessions(semester).map_err(text)
}

#[tauri::command]
pub fn update_session(app: State<App>, id: i64, about: About) -> Reply<()> {
    store(&app).update_session(id, &about).map_err(text)
}

#[tauri::command]
pub fn delete_session(app: State<App>, id: i64) -> Reply<()> {
    store(&app).delete_session(id).map_err(text)
}

#[tauri::command]
pub fn study(app: State<App>) -> Reply<Study> {
    store(&app).study().map_err(text)
}

#[tauri::command]
pub fn save_study(app: State<App>, study: Study) -> Reply<()> {
    store(&app).save_study(&study).map_err(text)
}

// ---- Нагадування ----

fn now() -> NaiveDateTime {
    Local::now().naive_local()
}

#[tauri::command]
pub fn reminders(app: State<App>) -> Reply<Vec<Reminder>> {
    store(&app).reminders(now()).map_err(text)
}

#[tauri::command]
pub fn mark_reminders_seen(app: State<App>) -> Reply<()> {
    store(&app).mark_reminders_seen(now()).map_err(text)
}

#[derive(Serialize)]
pub struct RemindTime {
    at: NaiveDateTime,
    passed: bool,
}

/// Коли прийде нагадування про такий термін, щоб показати це у вікні завдання.
#[tauri::command]
pub fn remind_time(date: NaiveDate, time: Option<String>, hours: i64) -> RemindTime {
    let at = remind_at(date, time.as_deref(), hours);
    RemindTime { at, passed: at <= now() }
}

#[tauri::command]
pub fn background_enabled() -> bool {
    background::enabled()
}

#[tauri::command]
pub fn set_background(enabled: bool) -> Reply<()> {
    background::set_enabled(enabled)
}

#[derive(Serialize)]
pub struct TaskPlace {
    semester_id: i64,
    subject_id: i64,
    task_id: i64,
}

/// Завдання, яке відкрили зі сповіщення. Віддається один раз.
#[tauri::command]
pub fn opened_task(app: State<App>) -> Reply<Option<TaskPlace>> {
    let task = app.opened.lock().unwrap_or_else(|e| e.into_inner()).take();
    let Some(task_id) = task else { return Ok(None) };
    let place = store(&app).task_place(task_id).map_err(text)?;
    Ok(place.map(|(semester_id, subject_id)| TaskPlace { semester_id, subject_id, task_id }))
}

#[tauri::command(async)]
pub fn add_task_files(app: State<App>, task: i64, paths: Vec<PathBuf>) -> Reply<()> {
    store(&app).add_task_files(task, &paths).map_err(text)
}

#[tauri::command]
pub fn add_task_link(app: State<App>, task: i64, url: String, name: String) -> Reply<()> {
    store(&app).add_task_link(task, &url, &name).map_err(text)
}

#[tauri::command]
pub fn delete_task_file(app: State<App>, id: i64) -> Reply<()> {
    store(&app).delete_task_file(id).map_err(text)
}

#[tauri::command(async)]
pub fn notes(app: State<App>, query: String) -> Reply<Vec<Note>> {
    store(&app).notes(&query).map_err(text)
}

#[tauri::command]
pub fn create_note(app: State<App>, semester: i64, input: NoteInput, text: String) -> Reply<i64> {
    store(&app).create_note(semester, &input, &text).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn update_note(app: State<App>, id: i64, input: NoteInput) -> Reply<()> {
    store(&app).update_note(id, &input).map_err(text)
}

#[tauri::command]
pub fn delete_note(app: State<App>, id: i64) -> Reply<()> {
    store(&app).delete_note(id).map_err(text)
}

#[tauri::command]
pub fn note_text(app: State<App>, id: i64) -> Reply<String> {
    store(&app).note_text(id).map_err(text)
}

#[tauri::command]
pub fn save_note(app: State<App>, id: i64, text: String, base: String) -> Reply<PageSave> {
    store(&app).save_note(id, &text, &base).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn attach(app: State<App>, paths: Vec<PathBuf>) -> Reply<Vec<String>> {
    store(&app).attach(&paths).map_err(text)
}

#[tauri::command]
pub fn link_targets(app: State<App>) -> Reply<Vec<LinkTarget>> {
    store(&app).link_targets().map_err(text)
}

#[tauri::command(async)]
pub fn search(app: State<App>, query: String) -> Reply<Vec<Hit>> {
    store(&app).search(&query).map_err(text)
}

// ---- Файли: перегляд і відкриття в іншій програмі ----

/// Файл, на який показує інтерфейс. Шлях на диску знає лише база.
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum FileRef {
    /// Матеріал теми або виконана робота.
    Topic { id: i64 },
    /// Умова завдання.
    Task { id: i64 },
    /// Вкладення нотатки.
    Note { name: String },
}

fn file_path(app: &State<App>, file: &FileRef) -> Reply<PathBuf> {
    let store = store(app);
    let path = match file {
        FileRef::Topic { id } => store.file_path(*id),
        FileRef::Task { id } => store.task_file_path(*id),
        FileRef::Note { name } => store.attachment_path(name).map(Some),
    };
    let path = path.map_err(text)?.ok_or("Це посилання, а не файл.")?;
    if !path.exists() {
        return Err(format!("На диску немає: {}", path.display()));
    }
    Ok(path)
}

/// Вміст файлу для перегляду в Lumenis. Документи й презентації віддає вже як PDF.
#[tauri::command(async)]
pub fn read_file(app: State<App>, file: FileRef) -> Reply<Response> {
    let mut path = file_path(&app, &file)?;
    if office::is_document(&path) {
        path = office::to_pdf(&path)?;
    }
    let bytes = std::fs::read(&path).map_err(|e| format!("Не вдалося прочитати {}: {e}", path.display()))?;
    Ok(Response::new(bytes))
}

/// Усі файли предмета: з тем, завдань і нотаток.
#[tauri::command(async)]
pub fn subject_files(app: State<App>, subject: i64) -> Reply<Vec<SubjectFile>> {
    store(&app).subject_files(subject).map_err(text)
}

/// Копіює файли предмета в нову папку всередині вибраної.
#[tauri::command(async)]
pub fn save_subject_files(app: State<App>, subject: i64, target: PathBuf) -> Reply<Collected> {
    // База звільняється до копіювання, щоб великі файли не зупиняли вікно.
    let collection = store(&app).collect(subject, &target).map_err(text)?;
    collection.save().map_err(text)
}

#[tauri::command(async)]
pub fn save_file(app: State<App>, file: FileRef, target: PathBuf) -> Reply<()> {
    save_copy(&file_path(&app, &file)?, &target).map_err(text)
}

#[tauri::command(async)]
pub fn share_ways() -> share::Ways {
    share::ways()
}

/// Передає файли вибраній програмі. Отримувача користувач вибирає вже в ній.
#[tauri::command(async)]
pub fn share_files(handle: AppHandle, app: State<App>, files: Vec<FileRef>, way: share::Way) -> Reply<()> {
    let paths = files.iter().map(|f| file_path(&app, f)).collect::<Reply<Vec<_>>>()?;
    share::share(&handle, way, paths)
}

fn open_path(handle: &AppHandle, path: PathBuf) -> Reply<()> {
    if !path.exists() {
        return Err(format!("На диску немає: {}", path.display()));
    }
    handle
        .opener()
        .open_path(path.to_string_lossy(), None::<&str>)
        .map_err(|e| format!("Не вдалося відкрити {}: {e}", path.display()))
}

#[tauri::command]
pub fn open_file(handle: AppHandle, app: State<App>, file: FileRef) -> Reply<()> {
    open_path(&handle, file_path(&app, &file)?)
}

#[tauri::command]
pub fn open_data_folder(handle: AppHandle, app: State<App>) -> Reply<()> {
    open_path(&handle, app.data_dir.clone())
}

#[tauri::command]
pub fn open_topic_folder(handle: AppHandle, app: State<App>, id: i64) -> Reply<()> {
    let path = store(&app).topic_dir(id).map_err(text)?;
    open_path(&handle, path)
}

#[tauri::command]
pub fn open_url(handle: AppHandle, url: String) -> Reply<()> {
    let url = web_address(&url).map_err(text)?;
    handle
        .opener()
        .open_url(url, None::<&str>)
        .map_err(|e| format!("Не вдалося відкрити посилання: {e}"))
}
