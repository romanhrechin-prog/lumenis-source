//! Синхронізація між комп'ютерами через Google Drive користувача. Власного сервера немає:
//! Lumenis створює на Drive свою папку й бачить лише файли, які сам туди поклав.
//!
//! * [`client`] входить в акаунт і передає файли.
//! * [`sync`] вирішує, відправити дані, отримати їх чи спитати користувача.

pub mod client;
pub mod sync;

pub use client::{Drive, Fault, Service, SignIn};
pub use sync::{Conflict, Device, Outcome, Progress, Side};
