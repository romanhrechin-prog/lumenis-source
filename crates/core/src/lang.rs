//! Мова того, що Lumenis показує поза вікном (сповіщення) або пише у файли (розділи нової теми).
//! Решта текстів звідси завжди українською: інтерфейс перекладає їх сам, див. `src/lib/i18n.ts`.

use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Uk,
    En,
    Pl,
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

impl Lang {
    /// Незнайомий код означає українську.
    pub fn from_code(code: &str) -> Self {
        match code.trim() {
            "en" => Lang::En,
            "pl" => Lang::Pl,
            _ => Lang::Uk,
        }
    }

    pub fn code(self) -> &'static str {
        self.pick("uk", "en", "pl")
    }

    pub fn pick<T>(self, uk: T, en: T, pl: T) -> T {
        match self {
            Lang::Uk => uk,
            Lang::En => en,
            Lang::Pl => pl,
        }
    }

    pub fn current() -> Self {
        match CURRENT.load(Ordering::Relaxed) {
            1 => Lang::En,
            2 => Lang::Pl,
            _ => Lang::Uk,
        }
    }

    pub fn set_current(self) {
        CURRENT.store(self.pick(0, 1, 2), Ordering::Relaxed);
    }
}
