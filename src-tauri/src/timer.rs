//! Таймер фокусу. Він іде тут, а не в інтерфейсі, бо у згорнутому вікні браузер
//! сповільнює свої таймери.

use crate::{commands::text, notifications, show, store, App};
use lumenis_core::lang::Lang;
use lumenis_core::store::{About, Moment, Phase, Timer};
use serde::Serialize;
use std::sync::MutexGuard;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, State};

type Reply<T> = Result<T, String>;

const TICK: Duration = Duration::from_millis(500);
/// Як часто записувати, скільки минуло: стільки часу зникне, якщо вимкнеться світло.
const CHECKPOINT: Duration = Duration::from_secs(15);

/// Замок таймера завжди береться раніше за замок бази.
pub fn lock<'a>(app: &'a State<App>) -> MutexGuard<'a, Option<Timer>> {
    app.timer.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Serialize)]
pub struct TimerView {
    phase: Phase,
    /// Секунди.
    planned: f64,
    elapsed: f64,
    running: bool,
    semester_id: i64,
    /// Назва предмета, бо він може бути з іншого семестру.
    subject: Option<String>,
    #[serde(flatten)]
    about: About,
}

#[tauri::command]
pub fn timer(app: State<App>) -> Reply<Option<TimerView>> {
    let timer = lock(&app);
    let Some(timer) = timer.as_ref() else { return Ok(None) };
    let subject = match timer.about.subject_id {
        Some(id) => store(&app).subject_name(id).map_err(text)?,
        None => None,
    };
    Ok(Some(TimerView {
        phase: timer.phase,
        planned: timer.planned.as_secs_f64(),
        elapsed: timer.elapsed(Moment::now()).as_secs_f64(),
        running: timer.running(),
        semester_id: timer.semester_id,
        subject,
        about: timer.about.clone(),
    }))
}

#[tauri::command]
pub fn start_timer(app: State<App>, phase: Phase, semester: i64, about: About) -> Reply<()> {
    let mut timer = lock(&app);
    if timer.as_ref().is_some_and(|t| t.phase == Phase::Focus) {
        return Err("Спершу заверши поточну сесію.".into());
    }
    let mut store = store(&app);
    store.check_about(&about).map_err(text)?;
    let study = store.study().map_err(text)?;
    let minutes = if phase == Phase::Focus { study.focus_minutes } else { study.break_minutes };
    let now = Moment::now();
    let next = Timer::start(phase, minutes, semester, about, now);
    store.save_timer(Some(&next), now).map_err(text)?;
    *timer = Some(next);
    Ok(())
}

fn change(app: &State<App>, action: impl FnOnce(&mut Timer, Moment)) -> Reply<()> {
    let mut timer = lock(app);
    let Some(timer) = timer.as_mut() else { return Ok(()) };
    let now = Moment::now();
    action(timer, now);
    store(app).save_timer(Some(timer), now).map_err(text)
}

#[tauri::command]
pub fn pause_timer(app: State<App>) -> Reply<()> {
    change(&app, Timer::pause)
}

#[tauri::command]
pub fn resume_timer(app: State<App>) -> Reply<()> {
    change(&app, Timer::resume)
}

#[tauri::command]
pub fn describe_timer(app: State<App>, about: About) -> Reply<()> {
    store(&app).check_about(&about).map_err(text)?;
    change(&app, |timer, _| timer.about = about)
}

/// Завершує раніше часу. Повертає, чи збережено сесію.
#[tauri::command]
pub fn stop_timer(app: State<App>) -> Reply<bool> {
    let mut slot = lock(&app);
    let Some(timer) = slot.as_ref() else { return Ok(false) };
    let saved = store(&app).finish_timer(timer, Moment::now()).map_err(text)?;
    *slot = None;
    Ok(saved)
}

/// Записує в базу, скільки вже минуло.
pub fn checkpoint(app: &State<App>) -> Reply<()> {
    match lock(app).as_ref() {
        Some(timer) => store(app).save_timer(Some(timer), Moment::now()).map_err(text),
        None => Ok(()),
    }
}

/// Стежить за кінцем фокусу й перерви, доки застосунок відкрито.
pub fn watch(handle: &AppHandle) {
    let mut written = Instant::now();
    loop {
        std::thread::sleep(TICK);
        let app = handle.state::<App>();
        let result = match finish(&app) {
            Ok(Some((title, body))) => {
                let _ = handle.emit("timer", ());
                let handle = handle.clone();
                notifications::send(&title, &body, move || show(&handle, None)).map_err(|e| e.to_string())
            }
            Ok(None) if written.elapsed() >= CHECKPOINT => {
                written = Instant::now();
                checkpoint(&app)
            }
            Ok(None) => Ok(()),
            Err(e) => Err(e),
        };
        if let Err(e) = result {
            eprintln!("Таймер: {e}");
        }
    }
}

/// Якщо час вийшов, зберігає сесію й починає перерву. Повертає текст сповіщення.
fn finish(app: &State<App>) -> Reply<Option<(String, String)>> {
    let mut slot = lock(app);
    let now = Moment::now();
    let Some(timer) = slot.as_ref().filter(|t| t.finished(now)) else { return Ok(None) };
    let mut store = store(app);
    store.finish_timer(timer, now).map_err(text)?;
    if timer.phase == Phase::Break {
        *slot = None;
        let (title, body) = Lang::current().pick(
            ("Перерва закінчилась", "Можна починати наступну сесію."),
            ("Break is over", "You can start the next session."),
            ("Koniec przerwy", "Możesz zacząć następną sesję."),
        );
        return Ok(Some((title.into(), body.into())));
    }
    let minutes = timer.planned.as_secs() / 60;
    let subject = timer.about.subject_id.and_then(|id| store.subject_name(id).ok().flatten());
    let rest = store.study().map_err(text)?.break_minutes;
    let next = Timer::start(Phase::Break, rest, timer.semester_id, timer.about.clone(), now);
    let saved = store.save_timer(Some(&next), now);
    *slot = Some(next);
    saved.map_err(text)?;
    let min = Lang::current().pick("хв", "min", "min");
    let worked = [Some(format!("{minutes} {min}")), subject].into_iter().flatten().collect::<Vec<_>>().join(" · ");
    let (title, body) = Lang::current().pick(
        ("Час на перерву", format!("Зараховано {worked}. Перерва {rest} хв уже почалась.")),
        ("Time for a break", format!("Saved: {worked}. Your {rest} min break has started.")),
        ("Czas na przerwę", format!("Zapisano {worked}. Przerwa {rest} min już trwa.")),
    );
    Ok(Some((title.into(), body)))
}
