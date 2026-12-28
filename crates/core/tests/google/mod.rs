//! Маленький сервер замість Google: вхід і та частина Drive API, якою користується Lumenis.
#![allow(dead_code)]

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct Item {
    pub about: Value,
    pub body: Vec<u8>,
}

#[derive(Default)]
pub struct Data {
    pub items: BTreeMap<String, Item>,
    pub last: usize,
    /// Скільки файлів завантажено на сервер і з нього.
    pub sent: usize,
    pub received: usize,
    /// Відповідати помилкою на все.
    pub broken: Option<(u16, Value)>,
    pub signed_out: bool,
    /// Розпочаті великі завантаження.
    pub started: BTreeMap<String, Value>,
    /// Виконується один раз, коли з'являється нова версія: інший комп'ютер устигає раніше.
    pub race: Option<Value>,
}

#[derive(Clone)]
pub struct Google {
    pub url: String,
    pub data: Arc<Mutex<Data>>,
}

impl Data {
    fn add(&mut self, mut about: Value, body: Vec<u8>) -> Value {
        self.last += 1;
        let id = format!("id{:06}", self.last);
        about["id"] = json!(id);
        about["createdTime"] = json!(format!("2026-12-28T10:00:00.{:03}Z", self.last));
        if about["mimeType"].is_null() {
            about["size"] = json!(body.len().to_string());
            about["sha256Checksum"] = json!(Sha256::digest(&body).iter().map(|b| format!("{b:02x}")).collect::<String>());
        }
        self.items.insert(id, Item { about: about.clone(), body });
        about
    }

    pub fn with_role(&self, role: &str) -> Vec<&Item> {
        self.items.values().filter(|i| i.about["appProperties"]["lumenis"] == role).collect()
    }

    /// Розуміє саме ті запити, які надсилає Lumenis.
    fn matches(&self, about: &Value, query: &str) -> bool {
        query.split(" and trashed").next().unwrap().split(" and mimeType").next().unwrap();
        let mut rest = query.to_string();
        if let Some(start) = rest.find("appProperties has {") {
            let end = rest[start..].find('}').unwrap() + start;
            let role = rest[start..end].split("value='").nth(1).unwrap().split('\'').next().unwrap().to_string();
            rest.replace_range(start..=end, "true");
            if about["appProperties"]["lumenis"] != role {
                return false;
            }
        }
        rest.split(" and ").all(|part| match part.trim() {
            "true" | "trashed = false" => true,
            p if p.starts_with("mimeType = ") => about["mimeType"].as_str() == p.split('\'').nth(1),
            p if p.ends_with(" in parents") => about["parents"][0].as_str() == p.split('\'').nth(1),
            p => panic!("незнайомий запит: {p}"),
        })
    }
}

fn decode(text: &str) -> String {
    let mut out = Vec::new();
    let mut bytes = text.bytes();
    while let Some(b) = bytes.next() {
        out.push(match b {
            b'+' => b' ',
            b'%' => {
                let hex = [bytes.next().unwrap(), bytes.next().unwrap()];
                u8::from_str_radix(std::str::from_utf8(&hex).unwrap(), 16).unwrap()
            }
            b => b,
        });
    }
    String::from_utf8(out).unwrap()
}

fn answer(stream: TcpStream, url: &str, data: &Mutex<Data>) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let mut words = line.split(' ');
    let (method, target) = (words.next().unwrap_or_default().to_string(), words.next().unwrap_or_default().to_string());
    let mut headers = BTreeMap::new();
    loop {
        let mut header = String::new();
        reader.read_line(&mut header)?;
        match header.trim().split_once(':') {
            Some((name, value)) => headers.insert(name.to_lowercase(), value.trim().to_string()),
            None => break,
        };
    }
    let header = |name: &str| headers.get(name).cloned().unwrap_or_default();
    assert!(!headers.contains_key("transfer-encoding"), "{method} {target}: Google чекає на Content-Length");
    let mut body = vec![0; header("content-length").parse().unwrap_or(0)];
    reader.read_exact(&mut body)?;
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    let form = String::from_utf8_lossy(&body).into_owned();
    let field = |all: &str, name: &str| {
        all.split('&').filter_map(|p| p.split_once('=')).find(|(n, _)| *n == name).map(|(_, v)| decode(v)).unwrap_or_default()
    };

    let mut data = data.lock().unwrap();
    let mut extra = String::new();
    let mut status = 200;
    let mut reply = Vec::new();
    let mut say = |code: u16, value: Value| {
        status = code;
        reply = value.to_string().into_bytes();
    };
    let missing = json!({"error": {"errors": [{"reason": "notFound"}], "message": "File not found"}});
    if let Some((code, value)) = data.broken.clone() {
        say(code, value);
    } else if path == "/auth" {
        // Користувач погоджується одразу. Код — це виклик, щоб перевірити його далі.
        extra = format!("Location: {}?state={}&code={}\r\n", field(query, "redirect_uri"), field(query, "state"), field(query, "code_challenge"));
        say(302, json!({}));
    } else if path == "/token" {
        assert_eq!(field(&form, "client_secret"), "secret");
        if field(&form, "grant_type") == "authorization_code" {
            use base64::prelude::{Engine, BASE64_URL_SAFE_NO_PAD};
            assert_eq!(BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(field(&form, "code_verifier"))), field(&form, "code"));
            data.signed_out = false;
            say(200, json!({"refresh_token": "key", "access_token": "access", "scope": "openid https://www.googleapis.com/auth/drive.file"}));
        } else if data.signed_out || field(&form, "refresh_token") != "key" {
            say(400, json!({"error": "invalid_grant"}));
        } else {
            say(200, json!({"access_token": "access", "expires_in": 3600}));
        }
    } else if header("authorization") != "Bearer access" && !path.starts_with("/session/") {
        say(401, json!({"error": {"message": "Invalid Credentials"}}));
    } else if path == "/drive/v3/about" {
        say(200, json!({"user": {"emailAddress": "student@example.com"}}));
    } else if path == "/drive/v3/files" && method == "GET" {
        let query = field(query, "q");
        let files: Vec<_> = data.items.values().filter(|i| data.matches(&i.about, &query)).map(|i| i.about.clone()).collect();
        say(200, json!({"files": files}));
    } else if path == "/drive/v3/files" {
        let about = data.add(serde_json::from_slice(&body).unwrap(), Vec::new());
        say(200, about);
    } else if path == "/upload/drive/v3/files" && field(query, "uploadType") == "resumable" {
        let id = format!("s{}", data.started.len());
        data.started.insert(id.clone(), serde_json::from_slice(&body).unwrap());
        extra = format!("Location: {url}/session/{id}\r\n");
        say(200, json!({}));
    } else if path == "/upload/drive/v3/files" || path.starts_with("/session/") {
        let (about, content) = match path.strip_prefix("/session/") {
            Some(id) => (data.started[id].clone(), body),
            None => {
                let boundary = header("content-type").split("boundary=").nth(1).unwrap().to_string();
                let find = |from: usize, what: &[u8]| body[from..].windows(what.len()).position(|w| w == what).unwrap() + from;
                let start = find(0, b"\r\n\r\n") + 4;
                let end = find(start, format!("\r\n--{boundary}").as_bytes());
                let content = find(end + 2, b"\r\n\r\n") + 4;
                let last = body.len() - format!("\r\n--{boundary}--").len();
                (serde_json::from_slice::<Value>(&body[start..end]).unwrap(), body[content..last].to_vec())
            }
        };
        if about["appProperties"]["lumenis"] == "version" {
            if let Some(mut rival) = data.race.take() {
                let mut other = about.clone();
                rival["files"] = json!({});
                other["name"] = json!("інший");
                data.add(other, rival.to_string().into_bytes());
            }
        } else {
            data.sent += 1;
        }
        let about = data.add(about, content);
        say(200, about);
    } else if let Some(id) = path.strip_prefix("/drive/v3/files/") {
        match (method.as_str(), data.items.get(id).cloned()) {
            (_, None) => say(404, missing),
            ("DELETE", _) => {
                data.items.remove(id);
                status = 204;
            }
            (_, Some(item)) => {
                if item.about["appProperties"]["lumenis"] == "file" {
                    data.received += 1;
                }
                reply = item.body;
            }
        }
    } else {
        say(404, missing);
    }
    let mut stream = reader.into_inner();
    write!(stream, "HTTP/1.1 {status} X\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n", reply.len())?;
    stream.write_all(&reply)
}

impl Google {
    pub fn start(port: u16) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", port)).unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let google = Self { url, data: Default::default() };
        let shared = google.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let shared = shared.clone();
                std::thread::spawn(move || answer(stream, &shared.url, &shared.data));
            }
        });
        google
    }
}
