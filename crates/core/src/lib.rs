//! Логіка Lumenis, яка не залежить від інтерфейсу.
//!
//! * [`schedule`] читає файл розкладу .xlsx і повертає заняття з датами.
//! * [`store`] зберігає семестри, предмети, теми, завдання, оцінки, події й сесії фокусу в SQLite.
//! * [`moodle`] читає курси з навчальної платформи й порівнює їх із предметами.
//! * [`drive`] тримає дані однаковими на кількох комп'ютерах через Google Drive користувача.
//! * [`page`] описує файл .md зі сторінкою теми.
//! * [`lang`] пам'ятає мову сповіщень і нових сторінок.

pub mod drive;
pub mod lang;
pub mod moodle;
pub mod page;
pub mod schedule;
pub mod store;
pub mod text;

/// Помилка з текстом, який можна показати користувачеві.
#[derive(Debug)]
pub struct Error(pub String);

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Self(format!("Помилка бази даних: {e}"))
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Self(format!("Пошкоджені дані в базі: {e}"))
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Self(format!("Помилка доступу до файлу: {e}"))
    }
}
