//! Вхід через Google і запити до Drive API v3.

use base64::prelude::{Engine, BASE64_URL_SAFE_NO_PAD};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use ureq::http::Response;
use ureq::Body;

/// Доступ лише до файлів, які створив сам Lumenis.
const SCOPE: &str = "https://www.googleapis.com/auth/drive.file";
/// Більші файли Google просить надсилати окремим запитом після опису.
const SIMPLE: u64 = 5 * 1024 * 1024;
const FOLDER: &str = "application/vnd.google-apps.folder";
/// Скільки чекати, доки користувач увійде у браузері.
const PATIENCE: Duration = Duration::from_secs(600);

#[derive(Debug, Clone, PartialEq)]
pub enum Fault {
    /// Немає інтернету, або Google тимчасово не відповідає.
    Offline(String),
    /// Доступ відкликано або строк його дії минув.
    SignedOut,
    Other(String),
}

impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Fault::Offline(why) => write!(f, "Google Drive не відповідає: {why}"),
            Fault::SignedOut => f.write_str("Google просить увійти знову."),
            Fault::Other(text) => f.write_str(text),
        }
    }
}

impl From<crate::Error> for Fault {
    fn from(e: crate::Error) -> Self {
        Fault::Other(e.to_string())
    }
}

impl From<std::io::Error> for Fault {
    fn from(e: std::io::Error) -> Self {
        crate::Error::from(e).into()
    }
}

pub type Reply<T> = Result<T, Fault>;

/// Адреси Google і дані, під якими Lumenis там зареєстровано.
#[derive(Debug, Clone)]
pub struct Service {
    client_id: String,
    /// У програми на комп'ютері користувача це не таємниця, але Google його вимагає.
    client_secret: String,
    sign_in: String,
    token: String,
    api: String,
}

impl Service {
    pub fn google(client_id: &str, client_secret: &str) -> Self {
        Self {
            client_id: client_id.into(),
            client_secret: client_secret.into(),
            sign_in: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            token: "https://oauth2.googleapis.com/token".into(),
            api: "https://www.googleapis.com".into(),
        }
    }

    /// Пробний сервер на цьому ж комп'ютері.
    pub fn local(address: &str) -> Self {
        Self {
            client_id: "test".into(),
            client_secret: "secret".into(),
            sign_in: format!("{address}/auth"),
            token: format!("{address}/token"),
            api: address.into(),
        }
    }
}

fn agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .user_agent("Lumenis (gzip)")
        // Причину відмови Google пише в тілі відповіді.
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(60)))
        .timeout_recv_body(Some(Duration::from_secs(1800)))
        .timeout_send_body(Some(Duration::from_secs(1800)))
        .build()
        .into()
}

fn failure(e: ureq::Error) -> Fault {
    match e {
        ureq::Error::Timeout(_) => Fault::Offline("надто довго немає відповіді".into()),
        ureq::Error::HostNotFound => Fault::Offline("немає інтернету".into()),
        ureq::Error::Io(e) => Fault::Offline(e.kind().to_string()),
        _ => Fault::Offline("з'єднання не вдалося".into()),
    }
}

fn json_of(mut response: Response<Body>) -> Reply<Value> {
    let status = response.status().as_u16();
    let text = response.body_mut().with_config().limit(64 * 1024 * 1024).read_to_string().map_err(failure)?;
    let value: Value = serde_json::from_str(&text).unwrap_or_default();
    if (200..300).contains(&status) {
        return Ok(value);
    }
    let reason = value["error"]["errors"][0]["reason"].as_str().unwrap_or_default();
    Err(match (status, reason) {
        (401, _) => Fault::SignedOut,
        (_, "storageQuotaExceeded") => Fault::Other("На Google Drive закінчилося місце. Звільни його, і синхронізація продовжиться.".into()),
        (_, "insufficientPermissions" | "appNotAuthorizedToFile") => Fault::SignedOut,
        (_, "rateLimitExceeded" | "userRateLimitExceeded") | (429 | 500.., _) => Fault::Offline(format!("помилка {status}")),
        _ => Fault::Other(format!("Google Drive відмовив, помилка {status}: {}", value["error"]["message"].as_str().unwrap_or_default())),
    })
}

/// Випадковий рядок, який неможливо вгадати.
pub fn random() -> String {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).expect("no random numbers from the system");
    BASE64_URL_SAFE_NO_PAD.encode(bytes)
}

/// Вхід, який чекає на відповідь із браузера.
pub struct SignIn {
    service: Service,
    listener: TcpListener,
    redirect: String,
    state: String,
    verifier: String,
}

impl SignIn {
    pub fn new(service: &Service) -> Reply<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        listener.set_nonblocking(true)?;
        let redirect = format!("http://127.0.0.1:{}", listener.local_addr()?.port());
        Ok(Self { service: service.clone(), listener, redirect, state: random(), verifier: random() })
    }

    /// Сторінка Google, яку треба відкрити у браузері.
    pub fn address(&self) -> String {
        let challenge = BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(&self.verifier));
        let fields = [
            ("client_id", self.service.client_id.as_str()),
            ("redirect_uri", &self.redirect),
            ("response_type", "code"),
            ("scope", SCOPE),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
            ("state", &self.state),
            // Без цього повторний вхід може не дати постійного ключа.
            ("access_type", "offline"),
            ("prompt", "consent select_account"),
        ];
        let query = fields.map(|(name, value)| format!("{name}={}", encode(value))).join("&");
        format!("{}?{query}", self.service.sign_in)
    }

    /// Чекає, доки користувач увійде, і повертає постійний ключ доступу. `page` — що показати у
    /// браузері наприкінці.
    pub fn wait(self, page: &str, cancelled: &AtomicBool) -> Reply<String> {
        let end = Instant::now() + PATIENCE;
        let code = loop {
            if cancelled.load(Ordering::Relaxed) || Instant::now() > end {
                return Err(Fault::Other("Вхід через Google скасовано.".into()));
            }
            match self.listener.accept() {
                // Браузер може відкрити зайве з'єднання або просити значок сторінки.
                Ok((stream, _)) => match self.answer(stream, page) {
                    Ok(Some(code)) => break code?,
                    Ok(None) | Err(_) => {}
                },
                Err(_) => std::thread::sleep(Duration::from_millis(100)),
            }
        };
        let form = [
            ("client_id", self.service.client_id.as_str()),
            ("client_secret", &self.service.client_secret),
            ("code", &code),
            ("code_verifier", &self.verifier),
            ("grant_type", "authorization_code"),
            ("redirect_uri", &self.redirect),
        ];
        let answer = json_of(agent().post(&self.service.token).send_form(form).map_err(failure)?)?;
        if !answer["scope"].as_str().unwrap_or_default().split(' ').any(|s| s == SCOPE) {
            return Err(Fault::Other("Без дозволу на файли Google Drive синхронізація не працює. Увійди ще раз і постав галочку біля нього.".into()));
        }
        let key = answer["refresh_token"].as_str();
        key.map(String::from).ok_or_else(|| Fault::Other("Google не видав ключа доступу. Спробуй увійти ще раз.".into()))
    }

    fn answer(&self, stream: TcpStream, page: &str) -> std::io::Result<Option<Reply<String>>> {
        stream.set_nonblocking(false)?;
        stream.set_read_timeout(Some(Duration::from_secs(2)))?;
        let mut line = String::new();
        BufReader::new((&stream).take(16 * 1024)).read_line(&mut line)?;
        let query = line.split(' ').nth(1).and_then(|t| t.split_once('?')).map_or("", |(_, q)| q);
        let field = |name: &str| {
            query.split('&').find_map(|p| p.split_once('=').filter(|(n, _)| *n == name)).map(|(_, v)| decode(v))
        };
        // Без цього рядка відповідь могла надіслати стороння сторінка.
        let ours = field("state").as_ref() == Some(&self.state);
        let result = match (field("code"), field("error")) {
            (Some(code), _) if ours => Some(Ok(code)),
            (_, Some(_)) if ours => Some(Err(Fault::Other("Вхід через Google скасовано.".into()))),
            _ => None,
        };
        let (status, body) = if result.is_some() { ("200 OK", page) } else { ("404 Not Found", "") };
        write!(
            &stream,
            "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )?;
        Ok(result)
    }
}

fn encode(text: &str) -> String {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"-._~".contains(&b);
    text.bytes().map(|b| if plain(b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn decode(text: &str) -> String {
    let mut bytes = Vec::new();
    let mut rest = text.as_bytes();
    while let [first, tail @ ..] = rest {
        let code = tail.get(..2).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        match (first, code) {
            (b'%', Some(code)) => {
                bytes.push(code);
                rest = &tail[2..];
            }
            (b'+', _) => {
                bytes.push(b' ');
                rest = tail;
            }
            _ => {
                bytes.push(*first);
                rest = tail;
            }
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Файл або папка на Drive.
#[derive(Debug, Clone)]
pub struct Entry {
    pub id: String,
    pub size: u64,
    /// Порожній у папок.
    pub sha: String,
    /// «2026-12-28T10:15:00.000Z»: пізніший час більший і як текст.
    pub created: String,
    pub properties: BTreeMap<String, String>,
}

impl Entry {
    fn read(value: &Value) -> Self {
        let text = |name: &str| value[name].as_str().unwrap_or_default().to_string();
        Self {
            id: text("id"),
            // Google пише розмір рядком.
            size: text("size").parse().unwrap_or(0),
            sha: text("sha256Checksum"),
            created: text("createdTime"),
            properties: serde_json::from_value(value["appProperties"].clone()).unwrap_or_default(),
        }
    }
}

const FIELDS: &str = "id,size,sha256Checksum,createdTime,appProperties";

pub struct Drive {
    service: Service,
    key: String,
    /// Тимчасовий ключ і час, до якого він діє.
    access: Mutex<Option<(String, Instant)>>,
    agent: ureq::Agent,
}

impl Drive {
    /// `key` — постійний ключ, який повернув [`SignIn::wait`].
    pub fn new(service: &Service, key: &str) -> Self {
        Self { service: service.clone(), key: key.into(), access: Mutex::default(), agent: agent() }
    }

    fn access(&self) -> Reply<String> {
        let mut access = self.access.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((token, _)) = access.as_ref().filter(|(_, until)| Instant::now() < *until) {
            return Ok(format!("Bearer {token}"));
        }
        let form = [
            ("client_id", self.service.client_id.as_str()),
            ("client_secret", &self.service.client_secret),
            ("grant_type", "refresh_token"),
            ("refresh_token", &self.key),
        ];
        let mut response = self.agent.post(&self.service.token).send_form(form).map_err(failure)?;
        if response.status() == 400 {
            let text = response.body_mut().read_to_string().map_err(failure)?;
            return Err(if text.contains("invalid_grant") {
                Fault::SignedOut
            } else {
                Fault::Other("Google не прийняв ключ Lumenis. Онови застосунок.".into())
            });
        }
        let answer = json_of(response)?;
        let token = answer["access_token"].as_str().unwrap_or_default().to_string();
        let lasts = answer["expires_in"].as_u64().unwrap_or(0).saturating_sub(120);
        *access = Some((token.clone(), Instant::now() + Duration::from_secs(lasts)));
        Ok(format!("Bearer {token}"))
    }

    fn get(&self, path: &str, query: &[(&str, &str)]) -> Reply<Response<Body>> {
        let request = self.agent.get(format!("{}{path}", self.service.api)).header("Authorization", self.access()?);
        request.query_pairs(query.iter().copied()).call().map_err(failure)
    }

    /// Пошта, з якою ввійшов користувач.
    pub fn email(&self) -> Reply<String> {
        let about = json_of(self.get("/drive/v3/about", &[("fields", "user(emailAddress)")])?)?;
        Ok(about["user"]["emailAddress"].as_str().unwrap_or_default().into())
    }

    /// Усе, що відповідає запиту, від найстарішого.
    fn find(&self, query: &str) -> Reply<Vec<Entry>> {
        let mut found = Vec::new();
        let mut page = String::new();
        let fields = format!("nextPageToken,files({FIELDS})");
        loop {
            let mut fields = vec![("q", query), ("fields", &fields), ("pageSize", "1000"), ("spaces", "drive")];
            if !page.is_empty() {
                fields.push(("pageToken", &page));
            }
            let response = self.get("/drive/v3/files", &fields)?;
            // Папку, в якій шукаємо, видалили з Drive.
            if response.status() == 404 {
                return Ok(Vec::new());
            }
            let answer = json_of(response)?;
            found.extend(answer["files"].as_array().into_iter().flatten().map(Entry::read));
            match answer["nextPageToken"].as_str() {
                Some(next) => page = next.into(),
                None => break,
            }
        }
        found.sort_by(|a, b| (&a.created, &a.id).cmp(&(&b.created, &b.id)));
        Ok(found)
    }

    pub fn list(&self, folder: &str) -> Reply<Vec<Entry>> {
        self.find(&format!("'{folder}' in parents and trashed = false"))
    }

    /// Папка Lumenis із позначкою `role`. Якщо їх кілька, усі комп'ютери беруть найстарішу.
    pub fn folder(&self, role: &str, name: &str, parent: Option<&str>) -> Reply<String> {
        let mut query = format!("appProperties has {{ key='lumenis' and value='{role}' }} and mimeType = '{FOLDER}' and trashed = false");
        if let Some(parent) = parent {
            query += &format!(" and '{parent}' in parents");
        }
        if let Some(found) = self.find(&query)?.into_iter().next() {
            return Ok(found.id);
        }
        let mut about = json!({"name": name, "mimeType": FOLDER, "appProperties": {"lumenis": role}});
        if let Some(parent) = parent {
            about["parents"] = json!([parent]);
        }
        let request = self.agent.post(format!("{}/drive/v3/files", self.service.api)).query("fields", FIELDS);
        let created = json_of(request.header("Authorization", self.access()?).send_json(&about).map_err(failure)?)?;
        Ok(Entry::read(&created).id)
    }

    /// Створює на Drive файл і повертає його з відбитком, який порахував сам Google.
    pub fn upload(&self, folder: &str, name: &str, properties: Value, path: &Path) -> Reply<Entry> {
        let about = json!({"name": name, "parents": [folder], "appProperties": properties});
        let size = std::fs::metadata(path)?.len();
        let address = format!("{}/upload/drive/v3/files", self.service.api);
        let post = |kind| -> Reply<_> {
            let request = self.agent.post(&address).query("uploadType", kind).query("fields", FIELDS);
            Ok(request.header("Authorization", self.access()?))
        };
        if size <= SIMPLE {
            let boundary = random();
            let mut body = format!(
                "--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{about}\r\n--{boundary}\r\nContent-Type: application/octet-stream\r\n\r\n"
            )
            .into_bytes();
            File::open(path)?.read_to_end(&mut body)?;
            body.extend(format!("\r\n--{boundary}--").bytes());
            let request = post("multipart")?.header("Content-Type", format!("multipart/related; boundary={boundary}"));
            return Ok(Entry::read(&json_of(request.send(&body[..]).map_err(failure)?)?));
        }
        let request = post("resumable")?.header("X-Upload-Content-Length", size.to_string());
        let started = request.send_json(&about).map_err(failure)?;
        let Some(target) = started.headers().get("Location").and_then(|v| v.to_str().ok()).map(String::from) else {
            json_of(started)?;
            return Err(Fault::Offline("з'єднання не вдалося".into()));
        };
        let request = self.agent.put(target).header("Content-Length", size.to_string());
        let sent = request.send(ureq::SendBody::from_owned_reader(File::open(path)?.take(size))).map_err(failure)?;
        Ok(Entry::read(&json_of(sent)?))
    }

    pub fn read(&self, id: &str) -> Reply<Value> {
        json_of(self.get(&format!("/drive/v3/files/{id}"), &[("alt", "media")])?)
    }

    pub fn download(&self, id: &str, target: &Path) -> Reply<()> {
        let mut response = self.get(&format!("/drive/v3/files/{id}"), &[("alt", "media")])?;
        if !response.status().is_success() {
            json_of(response)?;
            return Err(Fault::Offline("з'єднання не вдалося".into()));
        }
        let mut file = File::create(target)?;
        let mut body = response.body_mut().with_config().limit(u64::MAX).reader();
        let mut buffer = vec![0; 1 << 16];
        loop {
            // Обрив зв'язку й повний диск — різні біди, тож читання й запис окремо.
            let read = body.read(&mut buffer).map_err(|e| Fault::Offline(e.kind().to_string()))?;
            if read == 0 {
                return Ok(());
            }
            file.write_all(&buffer[..read])?;
        }
    }

    /// Видаляє файл назавжди. Якщо його вже немає, це теж успіх.
    pub fn delete(&self, id: &str) -> Reply<()> {
        let request = self.agent.delete(format!("{}/drive/v3/files/{id}", self.service.api));
        let response = request.header("Authorization", self.access()?).call().map_err(failure)?;
        if response.status() == 404 {
            return Ok(());
        }
        json_of(response).map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_encoded_and_decoded() {
        assert_eq!(encode("http://a b/є"), "http%3A%2F%2Fa%20b%2F%D1%94");
        assert_eq!(decode("4%2F0A+b%D1%94%"), "4/0A bє%");
    }
}
