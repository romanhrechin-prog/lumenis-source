//! Де лежить папка даних. Запис про це не може бути в самій папці, тому він у
//! `~/.config/app.lumenis.desktop/data-dir.txt`; без нього дані в `~/Lumenis`.
//! Поруч у `language.txt` лежить мова сповіщень: сама програма пам'ятає її у своєму вікні.
//! Адреси визначаються без Tauri, бо потрібні й фоновому процесу без вікна.

use lumenis_core::lang::Lang;
use std::io::{Error, ErrorKind, Result};
use std::path::{Path, PathBuf};

/// `LUMENIS_DATA_DIR` для розробки й перевірок має перевагу над вибором користувача.
pub fn fixed_dir() -> Option<PathBuf> {
    std::env::var_os("LUMENIS_DATA_DIR").map(PathBuf::from)
}

fn missing(what: &str) -> Error {
    Error::new(ErrorKind::NotFound, format!("Не знайдено {what}."))
}

pub fn user_config() -> Result<PathBuf> {
    dirs::config_dir().ok_or_else(|| missing("папку налаштувань"))
}

/// Та сама папка, яку Tauri обирає за `identifier` із `tauri.conf.json`.
pub fn config_dir() -> Result<PathBuf> {
    Ok(user_config()?.join("app.lumenis.desktop"))
}

fn file() -> Result<PathBuf> {
    Ok(config_dir()?.join("data-dir.txt"))
}

/// Папка, вибрана в Налаштуваннях.
pub fn chosen_dir() -> Option<PathBuf> {
    let saved = std::fs::read_to_string(file().ok()?).ok()?;
    let saved = saved.trim_end_matches('\n');
    (!saved.is_empty()).then(|| PathBuf::from(saved))
}

pub fn data_dir() -> Result<PathBuf> {
    match fixed_dir().or_else(chosen_dir) {
        Some(dir) => Ok(dir),
        None => Ok(dirs::home_dir().ok_or_else(|| missing("домашню папку"))?.join("Lumenis")),
    }
}

pub fn save_data_dir(dir: &Path) -> std::result::Result<(), String> {
    let save = || -> Result<()> {
        std::fs::create_dir_all(config_dir()?)?;
        std::fs::write(file()?, format!("{}\n", dir.display()))
    };
    save().map_err(|e| format!("Не вдалося запам'ятати нову папку: {e}"))
}

fn language_file() -> Result<PathBuf> {
    Ok(config_dir()?.join("language.txt"))
}

pub fn language() -> Lang {
    Lang::from_code(&language_file().and_then(std::fs::read_to_string).unwrap_or_default())
}

pub fn save_language(lang: Lang) -> Result<()> {
    std::fs::create_dir_all(config_dir()?)?;
    std::fs::write(language_file()?, format!("{}\n", lang.code()))
}
