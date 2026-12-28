//! Системні сповіщення про дедлайни й кінець фокусу. Той самий код працює у вікні й у фоновому процесі.

use crate::settings;
use chrono::Local;
use lumenis_core::lang::Lang;
use lumenis_core::store::{Reminder, Store};
use notify_rust::{Hint, Notification};
use std::time::Duration;

const PAUSE: Duration = Duration::from_secs(20);

/// Перевіряє нагадування, доки `active` дозволяє. `open` отримує завдання, на
/// сповіщення про яке натиснули.
pub fn watch(open: impl Fn(i64) + Clone + Send + 'static, active: impl Fn() -> bool) {
    while active() {
        if let Err(e) = check(&open) {
            eprintln!("Нагадування: {e}");
        }
        std::thread::sleep(PAUSE);
    }
}

fn check(open: &(impl Fn(i64) + Clone + Send + 'static)) -> Result<(), Box<dyn std::error::Error>> {
    // Фоновий процес дізнається про зміну мови лише звідси.
    settings::language().set_current();
    // Базу відкриваємо щоразу заново: папку даних могли змінити або від'єднати.
    let Some(mut store) = Store::open_current(&settings::data_dir()?.join("lumenis.db"))? else {
        return Ok(());
    };
    for reminder in store.claim_reminders(Local::now().naive_local())? {
        if let Err(e) = remind(&reminder, open.clone()) {
            // Одразу після входу в систему сповіщення можуть бути ще не готові.
            store.release_reminder(&reminder)?;
            eprintln!("Нагадування: {e}");
        }
    }
    Ok(())
}

fn remind(reminder: &Reminder, open: impl Fn(i64) + Send + 'static) -> notify_rust::error::Result<()> {
    let when = reminder.when(Local::now().date_naive());
    let task = reminder.task_id;
    send(&reminder.title, &format!("{} {when} · {}", Lang::current().pick("Здати", "Due", "Oddać"), reminder.subject), move || open(task))
}

/// Показує сповіщення. `open` викликається, якщо на нього натиснули.
pub fn send(title: &str, body: &str, open: impl Fn() + Send + 'static) -> notify_rust::error::Result<()> {
    let shown = Notification::new()
        .appname("Lumenis")
        .icon("lumenis")
        // За цим іменем Plasma знаходить застосунок у своїх налаштуваннях сповіщень.
        .hint(Hint::DesktopEntry("Lumenis".into()))
        .summary(title)
        .body(&escape(body))
        .action("default", Lang::current().pick("Відкрити", "Open", "Otwórz"))
        .show()?;
    std::thread::spawn(move || {
        shown.wait_for_action(|action| {
            if action == "default" {
                open();
            }
        })
    });
    Ok(())
}

/// Текст сповіщення може містити розмітку, тож назви предметів екрануємо.
fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}
