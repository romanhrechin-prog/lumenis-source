//! Папки й файли на диску поруч із базою.

use crate::{Error, Result};
use chrono::Local;
use std::fs;
use std::path::{Path, PathBuf};

/// Сюди переїжджає все видалене: його можна повернути через файловий менеджер.
pub const TRASH: &str = "Видалене";

/// Назва, придатна для файлу в Linux і Windows та для посилань Obsidian.
pub fn safe_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| if c.is_control() || r#"/\:*?"<>|#^[]"#.contains(c) { ' ' } else { c })
        .collect();
    let words = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let short: String = words.chars().take(80).collect();
    let short = short.trim_matches(|c| c == '.' || c == ' ');
    if short.is_empty() { "Без назви".into() } else { short.into() }
}

/// Вільне ім'я в папці: `звіт.pdf`, `звіт (2).pdf`, …
pub fn free_name(dir: &Path, name: &str) -> String {
    let (stem, extension) = match name.rfind('.') {
        Some(dot) if dot > 0 => name.split_at(dot),
        _ => (name, ""),
    };
    let mut candidate = name.to_string();
    let mut n = 2;
    while fs::symlink_metadata(dir.join(&candidate)).is_ok() {
        candidate = format!("{stem} ({n}){extension}");
        n += 1;
    }
    candidate
}

/// Записує так, щоб збій посеред запису не зіпсував попередній файл.
pub fn write(path: &Path, text: &str) -> Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let temporary = path.with_extension("md.tmp");
    fs::write(&temporary, text)?;
    fs::rename(&temporary, path)?;
    Ok(())
}

/// Копіює файл у папку й повертає ім'я та розмір копії.
pub fn copy_into(source: &Path, dir: &Path) -> Result<(String, u64)> {
    copy_as(source, dir, |name| name.to_string())
}

/// Те саме, але ім'я копії ще перетворює `rename`.
pub fn copy_as(source: &Path, dir: &Path, rename: fn(&str) -> String) -> Result<(String, u64)> {
    let original = source.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if !source.is_file() {
        return Err(Error::new(format!("«{original}» не є файлом. Папку спершу запакуй у .zip.")));
    }
    fs::create_dir_all(dir)?;
    let name = free_name(dir, &rename(&original));
    let target = dir.join(&name);
    match fs::copy(source, &target) {
        Ok(size) => Ok((name, size)),
        Err(e) => {
            let _ = fs::remove_file(&target);
            Err(Error::new(format!("Не вдалося скопіювати «{original}»: {e}")))
        }
    }
}

/// Переносить файл або папку в «Видалене». Чого вже немає на диску, те пропускає.
pub fn discard(root: &Path, path: &Path) -> Result<()> {
    if fs::symlink_metadata(path).is_ok() {
        fs::rename(path, trash_path(root, path)?)?;
    }
    Ok(())
}

/// Копіює файл у «Видалене» перед тим, як його перезаписати.
pub fn keep_copy(root: &Path, path: &Path) -> Result<()> {
    if path.exists() {
        fs::copy(path, trash_path(root, path)?)?;
    }
    Ok(())
}

fn trash_path(root: &Path, path: &Path) -> Result<PathBuf> {
    let trash = root.join(TRASH);
    fs::create_dir_all(&trash)?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let name = free_name(&trash, &format!("{} {name}", Local::now().format("%Y-%m-%d")));
    Ok(trash.join(name))
}

/// Перейменовує папку; якщо її прибрали з диска, нічого не робить.
pub fn move_folder(from: &Path, to: &Path) -> Result<()> {
    if from != to && from.exists() {
        fs::rename(from, to)?;
    }
    Ok(())
}

pub fn read(path: &Path) -> Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(Error::new(format!("Не вдалося прочитати {}: {e}", path.display()))),
    }
}

/// Папка, якої ще немає на диску: `Назва`, `Назва (2)`, …
pub fn free_folder(parent: &Path, name: &str) -> PathBuf {
    let mut path = parent.join(name);
    let mut n = 2;
    while path.exists() {
        path = parent.join(format!("{name} ({n})"));
        n += 1;
    }
    path
}

/// Ім'я файлу, яке можна вставити в текст як `![[ім'я]]`.
pub fn linkable_name(name: &str) -> String {
    match name.rfind('.') {
        Some(dot) if dot > 0 => format!("{}.{}", safe_name(&name[..dot]), safe_name(&name[dot + 1..])),
        _ => safe_name(name),
    }
}

/// Копіює вміст папки з усіма підпапками, крім названих на верхньому рівні.
pub fn copy_all(from: &Path, to: &Path, skip: &dyn Fn(&str) -> bool) -> Result<()> {
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        if skip(&entry.file_name().to_string_lossy()) {
            continue;
        }
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            fs::create_dir_all(&target)?;
            copy_all(&entry.path(), &target, &|_| false)?;
        } else {
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}
