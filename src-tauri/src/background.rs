//! Нагадування, коли вікно закрите: `lumenis --background` без вікна, який запускається
//! разом із входом у систему. Вмикається в Налаштуваннях, запис лежить в автозапуску.

use crate::{notifications, settings};
use lumenis_core::lang::Lang;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::SystemTime;

fn entry() -> std::io::Result<PathBuf> {
    Ok(settings::user_config()?.join("autostart/Lumenis-reminders.desktop"))
}

/// Системні параметри Plasma вимикають автозапуск рядком `Hidden=true`.
pub fn enabled() -> bool {
    entry()
        .and_then(fs::read_to_string)
        .is_ok_and(|text| !text.lines().any(|line| line.trim() == "Hidden=true"))
}

pub fn set_enabled(on: bool) -> Result<(), String> {
    let change = || -> std::io::Result<()> {
        let entry = entry()?;
        if on {
            fs::create_dir_all(entry.parent().unwrap_or(Path::new(".")))?;
            fs::write(entry, desktop_entry(&std::env::current_exe()?))?;
        } else if entry.exists() {
            // Фоновий процес сам завершиться, коли помітить, що запису немає.
            fs::remove_file(entry)?;
        }
        Ok(())
    };
    change().map_err(|e| format!("Не вдалося змінити автозапуск: {e}"))?;
    ensure_running();
    Ok(())
}

fn desktop_entry(program: &Path) -> String {
    let program = program.display();
    let (name, comment) = Lang::current().pick(
        ("нагадування", "Сповіщення про дедлайни, коли Lumenis закрито"),
        ("reminders", "Deadline notifications while Lumenis is closed"),
        ("przypomnienia", "Powiadomienia o terminach, gdy Lumenis jest zamknięty"),
    );
    format!(
        "[Desktop Entry]\nType=Application\nName=Lumenis: {name}\nComment={comment}\n\
         Exec=\"{program}\" --background\nTryExec={program}\nIcon=lumenis\nTerminal=false\n"
    )
}

/// Запускає фоновий процес, якщо він увімкнений. Зайвий другий одразу завершиться.
pub fn ensure_running() {
    if enabled() {
        launch(&["--background".into()]);
    }
}

fn launch(args: &[String]) {
    let Ok(program) = std::env::current_exe() else { return };
    let started = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    match started {
        Ok(mut child) => drop(std::thread::spawn(move || child.wait())),
        Err(e) => eprintln!("Не вдалося запустити Lumenis: {e}"),
    }
}

pub fn run() {
    let Some(_lock) = lock() else { return };
    let program = std::env::current_exe().ok();
    let installed = program.as_deref().and_then(changed);
    notifications::watch(
        |task| launch(&["--task".into(), task.to_string()]),
        || {
            let Some(program) = &program else { return false };
            match changed(program) {
                // Застосунок видалили.
                None => false,
                // Застосунок оновили: далі працює вже нова версія.
                now if now != installed => restart(program),
                _ => enabled(),
            }
        },
    );
}

fn changed(program: &Path) -> Option<SystemTime> {
    fs::metadata(program).and_then(|m| m.modified()).ok()
}

/// Не дає працювати двом фоновим процесам. Знімається разом із завершенням процесу.
fn lock() -> Option<File> {
    let dir = settings::config_dir().ok()?;
    fs::create_dir_all(&dir).ok()?;
    let file = File::create(dir.join("background.lock")).ok()?;
    file.try_lock().ok()?;
    Some(file)
}

#[cfg(unix)]
fn restart(program: &Path) -> bool {
    use std::os::unix::process::CommandExt;
    eprintln!("{}", Command::new(program).arg("--background").exec());
    false
}

#[cfg(not(unix))]
fn restart(_: &Path) -> bool {
    false
}
