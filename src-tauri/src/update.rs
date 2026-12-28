//! Оновлення Lumenis. Tauri завантажує пакет і перевіряє підпис, а встановлює його `rpm`
//! через `pkexec`, який питає пароль адміністратора. Готові версії лежать у публічному
//! репозиторії lumenis-releases, як вони туди потрапляють, описано в `release/README.md`.

use crate::commands::Reply;
use crate::{store, timer, App};
use serde::Serialize;
use std::path::Path;
use std::process::{Command, Output};
use std::sync::Mutex;
use std::time::Duration;
use tauri::utils::{config::BundleType, platform::bundle_type};
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_updater::{Error, Update, UpdaterExt};

/// Тут лежать `stable.json` і `beta.json`: яка версія зараз остання в кожному каналі.
const CHANNELS: &str = "https://github.com/romanhrechin-prog/lumenis-releases/releases/download/channels";
const PACKAGE: &str = "lumenis";
const ATTEMPTS: u32 = 3;

fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// Оновлення, яке знайшла остання перевірка.
#[derive(Default)]
pub struct Updates {
    found: Mutex<Option<Update>>,
    /// Два встановлення водночас заважали б одне одному.
    installing: tokio::sync::Mutex<()>,
}

#[derive(Serialize)]
pub struct Available {
    version: String,
    notes: String,
}

/// Запущене з коду оновлюється разом із кодом, а не звідси.
pub fn supported() -> bool {
    matches!(bundle_type(), Some(BundleType::Rpm))
}

fn network(e: Error) -> String {
    match e {
        Error::Reqwest(_) | Error::Network(_) | Error::ReleaseNotFound => {
            "Не вдалося зв'язатися із сервером оновлень. Перевір інтернет і спробуй ще раз.".into()
        }
        Error::Minisign(_) => {
            "Завантажений файл не збігається з підписом Lumenis, тому не встановлений. Спробуй ще раз пізніше.".into()
        }
        e => format!("Не вдалося підготувати оновлення: {e}"),
    }
}

#[tauri::command]
pub async fn check_update(handle: AppHandle, app: State<'_, App>, beta: bool) -> Reply<Option<Available>> {
    if !supported() {
        return Ok(None);
    }
    let channel = if beta { "beta" } else { "stable" };
    let address = format!("{CHANNELS}/{channel}.json").parse().map_err(text)?;
    let found = handle
        .updater_builder()
        .endpoints(vec![address])
        .map_err(text)?
        // Без цього обірване з'єднання чекало б вічно.
        .configure_client(|c| c.connect_timeout(Duration::from_secs(20)).read_timeout(Duration::from_secs(30)))
        .build()
        .map_err(text)?
        .check()
        .await
        .map_err(network)?;
    let available = found.as_ref().map(|u| Available {
        version: u.version.clone(),
        notes: u.body.clone().unwrap_or_default(),
    });
    *app.updates.found.lock().unwrap_or_else(|e| e.into_inner()) = found;
    Ok(available)
}

/// Завантажує, перевіряє підпис, зберігає копію бази, встановлює й перезапускає Lumenis.
/// До встановлення на диску нічого не змінюється, тож після помилки працює стара версія.
#[tauri::command]
pub async fn install_update(handle: AppHandle, app: State<'_, App>) -> Reply<()> {
    let _alone = app.updates.installing.try_lock().map_err(|_| "Оновлення вже встановлюється.")?;
    let update = app.updates.found.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let update = update.ok_or("Оновлення вже неактуальне. Перевір ще раз.")?;

    // Цю версію могли поставити через dnf, поки вікно було відкрите.
    if !installed(&update.version) {
        let package = download(&handle, &update).await?;
        let _ = handle.emit("update-stage", "install");
        timer::checkpoint(&app)?;
        store(&app).keep_copy(&update.current_version).map_err(text)?;
        let version = update.version.clone();
        tauri::async_runtime::spawn_blocking(move || install(&package, &version)).await.map_err(text)??;
    }
    handle.restart()
}

/// Байти, які повертає Tauri, вже звірені з підписом і номером версії.
async fn download(handle: &AppHandle, update: &Update) -> Reply<Vec<u8>> {
    let mut attempt = 1;
    loop {
        let (mut done, mut shown) = (0, 0);
        let progress = |size: usize, total: Option<u64>| {
            done += size as u64;
            let percent = total.filter(|t| *t > 0).map_or(0, |t| done * 100 / t);
            if percent != shown {
                shown = percent;
                let _ = handle.emit("update-progress", percent);
            }
        };
        match update.download(progress, || {}).await {
            Ok(package) => return Ok(package),
            Err(Error::Reqwest(_) | Error::Network(_)) if attempt < ATTEMPTS => {
                tokio::time::sleep(Duration::from_secs(2 * u64::from(attempt))).await;
                attempt += 1;
            }
            Err(e) => return Err(network(e)),
        }
    }
}

fn installed(version: &str) -> bool {
    Command::new("rpm")
        .args(["-q", "--qf", "%{VERSION}", PACKAGE])
        .output()
        .is_ok_and(|o| o.status.success() && o.stdout == version.as_bytes())
}

/// Не `Update::install` із Tauri: після «Скасувати» у вікні пароля він запитав би пароль ще двічі
/// й не сказав би, чому встановити не вдалося.
fn install(package: &[u8], version: &str) -> Reply<()> {
    let failed = |e: std::io::Error| format!("Не вдалося підготувати оновлення: {e}");
    let folder = tempfile::Builder::new().prefix("lumenis-update-").tempdir().map_err(failed)?;
    let file = folder.path().join(format!("Lumenis-{version}.rpm"));
    std::fs::write(&file, package).map_err(failed)?;
    let output = upgrade(&file).map_err(|e| {
        format!("Не вдалося відкрити системне вікно для пароля: {e}. {}", by_hand(version))
    })?;
    match output.status.code() {
        Some(0) => Ok(()),
        _ if installed(version) => Ok(()),
        // Так pkexec каже, що вікно закрили або пароль не підійшов.
        Some(126 | 127) => Err("Система не дозволила встановити оновлення: потрібен пароль адміністратора. \
                                Нічого не змінилося, можна спробувати ще раз."
            .into()),
        _ => Err(format!(
            "Система не встановила оновлення, лишилася попередня версія. {}\n{}",
            by_hand(version),
            String::from_utf8_lossy(&output.stderr).trim()
        )),
    }
}

/// Від Fedora 45 rpm вимагає в пакеті ще й підпис GPG. Його немає, бо пакет уже звірено з нашим
/// ключем; цілість файлу rpm перевіряє й так.
fn upgrade(file: &Path) -> std::io::Result<Output> {
    Command::new("pkexec").args(["rpm", "-U", "--nosignature"]).arg(file).output()
}

fn by_hand(version: &str) -> String {
    format!(
        "Можна встановити вручну: sudo dnf install \
         https://github.com/romanhrechin-prog/lumenis-releases/releases/download/v{version}/Lumenis-{version}-1.x86_64.rpm"
    )
}
