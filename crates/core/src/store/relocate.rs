//! Перенесення папки даних в інше місце.

use super::{files, Store, DATABASE};
use crate::{Error, Result};
use std::fs;
use std::path::Path;

impl Store {
    /// Готує папку, з якою застосунок працюватиме після перезапуску. Порожня отримує копію
    /// всіх даних; папка, де вже є дані Lumenis, лишається як є. Стара папка не змінюється.
    pub fn relocate(&self, target: &Path) -> Result<()> {
        let root = self.root()?.canonicalize()?;
        let target = target.canonicalize()?;
        if target == root {
            return Err(Error::new("Дані вже лежать у цій папці."));
        }
        if target.starts_with(&root) || root.starts_with(&target) {
            return Err(Error::new("Вибери папку поза нинішньою папкою даних і не над нею."));
        }
        if target.join(DATABASE).exists() {
            return Ok(());
        }
        if fs::read_dir(&target)?.next().is_some() {
            return Err(Error::new("Папка не порожня. Створи нову порожню папку й вибери її."));
        }
        let copied = self.copy_data(&root, &target);
        if copied.is_err() {
            // Папка була порожня, тож усе в ній — наша незавершена копія.
            for entry in fs::read_dir(&target)?.flatten() {
                let path = entry.path();
                let _ = if path.is_dir() { fs::remove_dir_all(path) } else { fs::remove_file(path) };
            }
        }
        copied
    }

    fn copy_data(&self, root: &Path, target: &Path) -> Result<()> {
        files::copy_all(root, target, &|name| name.starts_with(DATABASE))?;
        // База остання: папка без неї ще не вважається папкою даних.
        self.db.execute("VACUUM INTO ?1", [target.join(DATABASE).to_string_lossy()])?;
        Ok(())
    }
}
