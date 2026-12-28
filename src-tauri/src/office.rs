//! DOCX, PPTX та інші офісні файли показуються як PDF. Перетворює їх LibreOffice, встановлений
//! у системі, а готовий PDF лежить у кеші, поки сам файл не зміниться.

use std::ffi::OsStr;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, SystemTime};
use std::{env, fs};

/// Той самий список є в `src/lib/files.ts`.
const EXTENSIONS: [&str; 9] = ["docx", "doc", "odt", "pptx", "ppt", "odp", "xlsx", "xls", "ods"];

/// Звичайному файлу досить кількох секунд; довше — LibreOffice завис.
const LIMIT_SECONDS: &str = "120";

/// Скільки зберігається PDF, який більше не відкривають.
const KEEP: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// Два LibreOffice з одним профілем одночасно не працюють.
static BUSY: Mutex<()> = Mutex::new(());

pub fn is_document(path: &Path) -> bool {
    let extension = path.extension().and_then(OsStr::to_str).unwrap_or_default();
    EXTENSIONS.iter().any(|e| e.eq_ignore_ascii_case(extension))
}

/// Адреса готового PDF.
pub fn to_pdf(source: &Path) -> Result<PathBuf, String> {
    let cache = dirs::cache_dir().ok_or("Не знайдено папку для тимчасових файлів.")?.join("app.lumenis.desktop/office");
    convert(source, &cache)
}

fn convert(source: &Path, cache: &Path) -> Result<PathBuf, String> {
    let failed = |e: std::io::Error| format!("Не вдалося підготувати файл до перегляду: {e}");
    let about = fs::metadata(source).map_err(failed)?;
    let mut hasher = DefaultHasher::new();
    (source, about.len(), about.modified().map_err(failed)?).hash(&mut hasher);
    let ready = cache.join(format!("{:016x}.pdf", hasher.finish()));

    let _busy = BUSY.lock().unwrap_or_else(|e| e.into_inner());
    if ready.exists() {
        // Час зміни показує, коли файл востаннє відкривали.
        let _ = fs::File::options().append(true).open(&ready).and_then(|f| f.set_modified(SystemTime::now()));
        return Ok(ready);
    }
    let program = ["soffice", "libreoffice"].into_iter().find_map(find).ok_or(
        "Щоб показувати документи, презентації й таблиці, потрібен LibreOffice. \
         Встанови його командою: sudo dnf install libreoffice-writer libreoffice-impress libreoffice-calc",
    )?;
    forget_old(cache);

    // Копія з простим ім'ям: ім'я PDF тоді відоме, а оригінал LibreOffice не блокує.
    let work = cache.join("work");
    let _ = fs::remove_dir_all(&work);
    fs::create_dir_all(&work).map_err(failed)?;
    let copy = work.join("file").with_extension(source.extension().unwrap_or_default().to_ascii_lowercase());
    fs::copy(source, &copy).map_err(failed)?;

    // timeout зупиняє й дочірні процеси. Окремий профіль потрібен, бо LibreOffice
    // користувача може бути відкрито, і тоді команда передала б роботу йому.
    let result = Command::new("timeout")
        .args(["--kill-after=5", LIMIT_SECONDS])
        .arg(program)
        .arg(format!("-env:UserInstallation={}", file_url(&cache.join("profile"))))
        .args(["--headless", "--norestore", "--convert-to", "pdf", "--outdir"])
        .arg(&work)
        .arg(&copy)
        .output();
    let pdf = work.join("file.pdf");
    let outcome = match result {
        Err(e) => Err(format!("Не вдалося запустити LibreOffice: {e}")),
        Ok(output) if output.status.code() == Some(124) => Err("LibreOffice надто довго готує цей файл.".into()),
        // Про помилку LibreOffice каже лише текстом, а код повертає 0.
        Ok(_) if !pdf.exists() => Err("LibreOffice не зміг прочитати цей файл. Можливо, він пошкоджений, захищений паролем або бракує частини LibreOffice: \
             sudo dnf install libreoffice-writer libreoffice-impress libreoffice-calc".into()),
        Ok(_) => fs::rename(&pdf, &ready).map_err(failed),
    };
    let _ = fs::remove_dir_all(&work);
    outcome.map(|()| ready)
}

pub fn find(program: &str) -> Option<PathBuf> {
    env::split_paths(&env::var_os("PATH")?).map(|dir| dir.join(program)).find(|path| path.is_file())
}

fn file_url(path: &Path) -> String {
    let mut url = String::from("file://");
    for byte in path.to_string_lossy().bytes() {
        if byte.is_ascii_alphanumeric() || b"/-_.~".contains(&byte) {
            url.push(byte as char);
        } else {
            url.push_str(&format!("%{byte:02X}"));
        }
    }
    url
}

fn forget_old(cache: &Path) {
    for entry in fs::read_dir(cache).into_iter().flatten().flatten() {
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|at| at.elapsed().is_ok_and(|age| age > KEEP));
        if old && entry.path().extension() == Some(OsStr::new("pdf")) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn office_files_are_recognised_by_extension() {
        assert!(is_document(Path::new("a/Лаб 1.DOCX")) && is_document(Path::new("b.pptx")));
        assert!(!is_document(Path::new("docx")) && !is_document(Path::new("a.pdf")));
        assert_eq!(file_url(Path::new("/a б/c")), "file:///a%20%D0%B1/c");
    }

    /// Потрібен LibreOffice, тож запускається окремо: `cargo test -p lumenis -- --ignored`.
    #[test]
    #[ignore]
    fn document_becomes_a_pdf_once() {
        let dir = env::temp_dir().join(format!("lumenis office {}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let source = dir.join("Звіт №1.odt");
        // LibreOffice дивиться на вміст, а не на розширення, тож досить простого тексту.
        fs::write(&source, "Привіт").unwrap();
        let pdf = convert(&source, &dir.join("cache")).unwrap();
        assert!(fs::read(&pdf).unwrap().starts_with(b"%PDF"));
        let made = fs::read(&pdf).unwrap();
        assert_eq!(convert(&source, &dir.join("cache")).unwrap(), pdf);
        assert_eq!(fs::read(&pdf).unwrap(), made);
        fs::remove_dir_all(dir).unwrap();
    }
}
