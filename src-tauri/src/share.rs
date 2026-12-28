//! Поділитися файлом: Lumenis лише передає його іншій програмі, а кому надіслати, вирішує користувач.

use crate::office::find;
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::{env, fs};
use tauri::AppHandle;
use tauri_plugin_opener::OpenerExt;

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Way {
    Telegram,
    /// KDE Connect.
    Phone,
    Bluetooth,
    Mail,
    /// Файли потрапляють у буфер обміну, як після «Копіювати» в Dolphin.
    Copy,
    /// Показати у файловому менеджері.
    Folder,
}

/// Програми, знайдені на цьому комп'ютері.
#[derive(Debug, Serialize)]
pub struct Ways {
    telegram: bool,
    phone: bool,
    bluetooth: bool,
    mail: bool,
}

pub fn ways() -> Ways {
    Ways {
        telegram: telegram().is_some(),
        phone: find("kdeconnect-handler").is_some(),
        bluetooth: find("bluedevil-sendfile").is_some() && has_bluetooth(),
        mail: find("xdg-email").is_some() && mail_takes_files(),
    }
}

pub fn share(handle: &AppHandle, way: Way, paths: Vec<PathBuf>) -> Result<(), String> {
    match way {
        Way::Telegram => {
            let telegram = telegram().ok_or("Telegram на цьому комп'ютері не знайдено.")?;
            run(telegram.command(&paths))
        }
        Way::Phone => run(with_files("kdeconnect-handler", &[], &paths)),
        Way::Bluetooth => run(with_files("bluedevil-sendfile", &["--files"], &paths)),
        Way::Mail => run(with_files("xdg-email", &["--attach"], &paths)),
        Way::Copy => copy(handle, paths),
        Way::Folder => handle
            .opener()
            .reveal_items_in_dir(paths)
            .map_err(|e| format!("Не вдалося показати файл у папці: {e}")),
    }
}

/// `програма прапорець файл прапорець файл…`
fn with_files(program: &str, flags: &[&str], paths: &[PathBuf]) -> Command {
    let mut command = Command::new(program);
    for path in paths {
        command.args(flags).arg(path);
    }
    command
}

fn run(mut command: Command) -> Result<(), String> {
    let name = command.get_program().to_string_lossy().into_owned();
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Не вдалося запустити {name}: {e}"))?;
    // Програма живе своїм життям; чекаємо на неї лише для того, щоб не лишити «зомбі».
    std::thread::spawn(move || child.wait());
    Ok(())
}

// ---- Telegram ----

#[derive(Debug, PartialEq)]
enum Telegram {
    Program(PathBuf),
    Flatpak,
}

impl Telegram {
    /// Шляхи після `--` Telegram сприймає як файли для надсилання й питає, кому їх надіслати.
    fn command(&self, paths: &[PathBuf]) -> Command {
        match self {
            Telegram::Program(program) => {
                let mut command = Command::new(program);
                command.arg("--").args(paths);
                command
            }
            // Flatpak не бачить файлів користувача, доки їх не передати між `@@`.
            Telegram::Flatpak => {
                let mut command = Command::new("flatpak");
                command.args(["run", "--file-forwarding", FLATPAK_ID, "--", "@@"]).args(paths).arg("@@");
                command
            }
        }
    }
}

const FLATPAK_ID: &str = "org.telegram.desktop";

fn telegram() -> Option<Telegram> {
    if let Some(program) = ["telegram-desktop", "Telegram"].into_iter().find_map(find) {
        return Some(Telegram::Program(program));
    }
    // Версія із сайту лежить будь-де, але сама додає себе в меню програм.
    applications().iter().filter_map(|dir| fs::read_dir(dir).ok()).flatten().flatten().find_map(|entry| {
        let name = entry.file_name().to_string_lossy().to_lowercase();
        if !name.contains("telegram") || !name.ends_with(".desktop") {
            return None;
        }
        launcher(&fs::read_to_string(entry.path()).ok()?)
    })
}

fn launcher(entry: &str) -> Option<Telegram> {
    let line = entry.lines().find_map(|l| l.strip_prefix("Exec="))?.trim();
    let program = match line.strip_prefix('"') {
        Some(quoted) => quoted.split('"').next()?,
        None => line.split_whitespace().next()?,
    };
    let path = Path::new(program);
    match path.file_name()?.to_str()? {
        "flatpak" => line.split_whitespace().any(|word| word == FLATPAK_ID).then_some(Telegram::Flatpak),
        name if name.to_lowercase().starts_with("telegram") => {
            if path.is_absolute() { path.is_file().then(|| path.into()) } else { find(program) }.map(Telegram::Program)
        }
        _ => None,
    }
}

fn applications() -> Vec<PathBuf> {
    let shared = env::var_os("XDG_DATA_DIRS")
        .filter(|dirs| !dirs.is_empty())
        .unwrap_or_else(|| OsString::from("/usr/local/share:/usr/share"));
    dirs::data_dir()
        .into_iter()
        .chain(env::split_paths(&shared))
        .map(|dir| dir.join("applications"))
        .collect()
}

// ---- Решта програм ----

fn has_bluetooth() -> bool {
    fs::read_dir("/sys/class/bluetooth").is_ok_and(|mut adapters| adapters.next().is_some())
}

/// Пошта у браузері вкладення з команди не бере, тож пропонувати її було б обманом.
fn mail_takes_files() -> bool {
    let output = Command::new("xdg-mime").args(["query", "default", "x-scheme-handler/mailto"]).output();
    let handler = output.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_lowercase()).unwrap_or_default();
    takes_files(&handler)
}

fn takes_files(handler: &str) -> bool {
    const CLIENTS: [&str; 6] = ["thunderbird", "betterbird", "kmail", "evolution", "geary", "claws"];
    CLIENTS.iter().any(|name| handler.contains(name))
}

// ---- Буфер обміну ----

#[cfg(target_os = "linux")]
fn copy(handle: &AppHandle, paths: Vec<PathBuf>) -> Result<(), String> {
    use gtk::{gdk, glib, TargetEntry, TargetFlags};

    let uris = paths
        .iter()
        .map(|path| glib::filename_to_uri(path, None).map(String::from))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    let (send, done) = std::sync::mpsc::channel();
    // GTK працює лише з головного потоку.
    handle
        .run_on_main_thread(move || {
            const GNOME: u32 = 1;
            let targets = [
                TargetEntry::new("text/uri-list", TargetFlags::empty(), 0),
                TargetEntry::new("x-special/gnome-copied-files", TargetFlags::empty(), GNOME),
            ];
            let copied = gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD).set_with_data(&targets, move |_, data, kind| {
                if kind == GNOME {
                    data.set(&data.target(), 8, format!("copy\n{}", uris.join("\n")).as_bytes());
                } else {
                    data.set_uris(&uris.iter().map(String::as_str).collect::<Vec<_>>());
                }
            });
            let _ = send.send(copied);
        })
        .map_err(|e| e.to_string())?;
    match done.recv() {
        Ok(true) => Ok(()),
        _ => Err("Не вдалося скопіювати файл.".into()),
    }
}

#[cfg(not(target_os = "linux"))]
fn copy(_: &AppHandle, _: Vec<PathBuf>) -> Result<(), String> {
    Err("Копіювання файлів працює лише в Linux.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(command: Command) -> Vec<String> {
        std::iter::once(command.get_program())
            .chain(command.get_args())
            .map(|word| word.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn telegram_is_recognised_by_its_menu_entry() {
        let flatpak = "[Desktop Entry]\nExec=/usr/bin/flatpak run --branch=stable --command=Telegram \
                       --file-forwarding org.telegram.desktop -- @@u %U @@\n";
        assert_eq!(launcher(flatpak), Some(Telegram::Flatpak));
        let dir = env::temp_dir().join(format!("lumenis tg {}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let program = dir.join("Telegram");
        fs::write(&program, "").unwrap();
        let entry = format!("Exec=\"{}\" -- %U", program.display());
        assert_eq!(launcher(&entry), Some(Telegram::Program(program.clone())));
        fs::remove_dir_all(dir).unwrap();
        assert_eq!(launcher(&entry), None);
        assert_eq!(launcher("Exec=firefox https://web.telegram.org"), None);
    }

    #[test]
    fn files_go_to_programs_as_separate_words() {
        let files = [PathBuf::from("/a/Звіт 1.pdf"), PathBuf::from("/a/2.png")];
        assert_eq!(words(Telegram::Program("tg".into()).command(&files)), ["tg", "--", "/a/Звіт 1.pdf", "/a/2.png"]);
        assert_eq!(
            words(Telegram::Flatpak.command(&files)),
            ["flatpak", "run", "--file-forwarding", FLATPAK_ID, "--", "@@", "/a/Звіт 1.pdf", "/a/2.png", "@@"]
        );
        assert_eq!(
            words(with_files("xdg-email", &["--attach"], &files)),
            ["xdg-email", "--attach", "/a/Звіт 1.pdf", "--attach", "/a/2.png"]
        );
        assert!(takes_files("org.mozilla.thunderbird.desktop") && !takes_files("org.mozilla.firefox.desktop"));
    }
}
