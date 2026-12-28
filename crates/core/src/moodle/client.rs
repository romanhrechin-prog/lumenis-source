//! Запити до Moodle через той самий API, яким користується її мобільний застосунок.

use super::marks::{self, RemoteGrade};
use super::{Assignment, Course, CourseInfo, Module, RemoteFile, Section};
use crate::store::linkable_name;
use crate::text::collapse;
use chrono::{DateTime, Local, NaiveDateTime};
use regex::Regex;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

/// Найбільший файл, який Lumenis завантажить сам.
const MAX_FILE: u64 = 500 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub enum Fault {
    /// Немає інтернету або платформа не відповідає.
    Offline(String),
    /// Ключ доступу більше не діє: треба ввійти знову.
    SignedOut,
    Other(String),
}

impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Fault::Offline(why) => write!(f, "Платформа не відповідає: {why}"),
            Fault::SignedOut => f.write_str("Платформа просить увійти знову."),
            Fault::Other(text) => f.write_str(text),
        }
    }
}

type Reply<T> = Result<T, Fault>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Account {
    pub user_id: i64,
    pub name: String,
    /// Назва платформи, як вона себе називає.
    pub platform: String,
}

pub struct Client {
    site: String,
    token: String,
    agent: ureq::Agent,
}

/// Адреса платформи без зайвого: приймає й скопійоване з рядка браузера.
pub fn site_address(input: &str) -> Reply<String> {
    static TAIL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)/(login|my|course|mod|user|calendar|index\.php)(/.*|\?.*|#.*)?$|[?#].*$").unwrap()
    });
    let text = input.trim();
    let text = if text.contains("://") { text.to_string() } else { format!("https://{text}") };
    let bad = || Fault::Other("Адреса платформи має виглядати як https://puw.wspa.pl.".into());
    let (scheme, rest) = text.split_once("://").ok_or_else(bad)?;
    let rest = TAIL.replace(rest, "");
    let rest = rest.trim_end_matches('/');
    let host = rest.split('/').next().unwrap_or_default();
    let name = host.split(':').next().unwrap_or_default();
    if name.is_empty() || host.contains('@') || rest.contains(char::is_whitespace) {
        return Err(bad());
    }
    // Пароль незахищеним з'єднанням не надсилаємо; виняток — сервер на цьому ж комп'ютері.
    let local = matches!(name, "localhost" | "127.0.0.1");
    match scheme.to_lowercase().as_str() {
        "http" if local => Ok(format!("http://{rest}")),
        "http" | "https" => Ok(format!("https://{rest}")),
        _ => Err(bad()),
    }
}

fn agent(limit: Option<Duration>) -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .user_agent("Mozilla/5.0 (Lumenis)")
        // Перенаправлення могло б віднести ключ доступу на інший сервер.
        .max_redirects(0)
        .max_redirects_will_error(false)
        .timeout_global(limit)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(60)))
        .timeout_recv_body(Some(Duration::from_secs(600)))
        .build()
        .into()
}

fn failure(e: ureq::Error) -> Fault {
    match e {
        ureq::Error::StatusCode(code) => Fault::Other(format!("Платформа відповіла помилкою {code}.")),
        ureq::Error::Timeout(_) => Fault::Offline("надто довго немає відповіді".into()),
        ureq::Error::HostNotFound => Fault::Offline("немає інтернету або адреса неправильна".into()),
        // Адреса запиту може містити ключ, тож повного тексту помилки не показуємо.
        ureq::Error::Io(e) => Fault::Offline(e.kind().to_string()),
        ureq::Error::Tls(_) | ureq::Error::Rustls(_) => {
            Fault::Other("Не вдалося перевірити захищене з'єднання з платформою.".into())
        }
        _ => Fault::Offline("з'єднання не вдалося".into()),
    }
}

fn post(agent: &ureq::Agent, url: &str, form: &[(String, String)]) -> Reply<Value> {
    let pairs = form.iter().map(|(k, v)| (k.as_str(), v.as_str()));
    let mut response = agent.post(url).send_form(pairs).map_err(failure)?;
    if response.status().is_redirection() {
        return Err(Fault::Other("Платформа має іншу адресу. Скопіюй її з рядка браузера після входу.".into()));
    }
    let text = response.body_mut().with_config().limit(64 * 1024 * 1024).read_to_string().map_err(failure)?;
    let value: Value = serde_json::from_str(&text)
        .map_err(|_| Fault::Other("За цією адресою немає Moodle або вона не приймає застосунки.".into()))?;
    match refusal(&value) {
        Some(fault) => Err(fault),
        None => Ok(value),
    }
}

/// Moodle повідомляє про помилки звичайною відповіддю з полями `error` чи `exception`.
fn refusal(value: &Value) -> Option<Fault> {
    let field = |name| value.get(name).and_then(Value::as_str);
    let message = field("error").or_else(|| field("exception").map(|e| field("message").unwrap_or(e)))?;
    Some(match field("errorcode").unwrap_or_default() {
        "invalidtoken" => Fault::SignedOut,
        "invalidlogin" => Fault::Other("Неправильний логін або пароль.".into()),
        "enablewsdescription" | "servicenotavailable" | "cannotcreatetoken" => {
            Fault::Other("Ця платформа не дозволяє вхід із застосунків.".into())
        }
        "forcepasswordchangenotice" | "sitepolicynotagreed" | "usernotfullysetup" => {
            Fault::Other("Платформа чекає на твою дію: увійди в неї через браузер, а потім повтори.".into())
        }
        _ => Fault::Other(format!("Платформа відмовила: {}", plain_text(message, 200))),
    })
}

impl Client {
    /// Обмінює логін і пароль на ключ доступу. Пароль після цього не потрібен і не зберігається.
    pub fn sign_in(site: &str, login: &str, password: &str) -> Reply<String> {
        let site = site_address(site)?;
        let form = [("username", login.trim()), ("password", password), ("service", "moodle_mobile_app")]
            .map(|(k, v)| (k.to_string(), v.to_string()));
        let answer = post(&agent(None), &format!("{site}/login/token.php"), &form)?;
        let token = answer.get("token").and_then(Value::as_str);
        token.map(String::from).ok_or_else(|| Fault::Other("Платформа не видала ключа доступу.".into()))
    }

    pub fn new(site: &str, token: &str) -> Reply<Self> {
        Ok(Self { site: site_address(site)?, token: token.into(), agent: agent(None) })
    }

    /// Для відповіді, якої користувач чекає після натискання: краще відкрити вже відоме, ніж зволікати.
    pub fn hurry(mut self) -> Self {
        self.agent = agent(Some(Duration::from_secs(6)));
        self
    }

    pub fn site(&self) -> &str {
        &self.site
    }

    fn call<T: DeserializeOwned>(&self, function: &str, params: &[(String, String)]) -> Reply<T> {
        let mut form: Vec<(String, String)> =
            [("wstoken", self.token.as_str()), ("wsfunction", function), ("moodlewsrestformat", "json")]
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .into();
        form.extend_from_slice(params);
        let value = post(&self.agent, &format!("{}/webservice/rest/server.php", self.site), &form)?;
        serde_json::from_value(value).map_err(|e| Fault::Other(format!("Незрозуміла відповідь платформи: {e}")))
    }

    pub fn account(&self) -> Reply<Account> {
        #[derive(Deserialize)]
        struct Raw {
            userid: i64,
            #[serde(default)]
            fullname: String,
            #[serde(default)]
            sitename: String,
        }
        let raw: Raw = self.call("core_webservice_get_site_info", &[])?;
        Ok(Account {
            user_id: raw.userid,
            name: plain_text(&raw.fullname, 200),
            platform: plain_text(&raw.sitename, 200),
        })
    }

    /// Курси, на які записано користувача.
    pub fn courses(&self, user: i64) -> Reply<Vec<CourseInfo>> {
        #[derive(Deserialize)]
        struct Raw {
            id: i64,
            fullname: String,
        }
        let raw: Vec<Raw> = self.call("core_enrol_get_users_courses", &[param("userid", user)])?;
        Ok(raw.into_iter().map(|c| CourseInfo { id: c.id, name: plain_text(&c.fullname, 300) }).collect())
    }

    /// Вміст курсу без завдань: їх додає [`Client::assignments`].
    pub fn course(&self, id: i64) -> Reply<Course> {
        let raw: Vec<RawSection> = self.call("core_course_get_contents", &[param("courseid", id)])?;
        let sections = raw
            .into_iter()
            .map(|s| Section {
                id: s.id,
                number: s.section,
                name: plain_text(&s.name, 300),
                modules: s.modules.into_iter().filter(|m| m.uservisible != Some(false)).map(RawModule::read).collect(),
            })
            .collect();
        Ok(Course { id, sections, grades: Vec::new() })
    }

    /// Оцінки користувача в курсі. Викладач може закрити журнал: тоді їх просто немає.
    pub fn grades(&self, course: i64, user: i64) -> Reply<Vec<RemoteGrade>> {
        let params = [param("courseid", course), param("userid", user)];
        match self.call::<marks::Report>("gradereport_user_get_grade_items", &params) {
            Ok(report) => Ok(report.read()),
            Err(Fault::Other(_)) => Ok(Vec::new()),
            Err(fault) => Err(fault),
        }
    }

    /// Чи пускає зараз кімната BigBlueButton. `None` — платформа про це не каже.
    pub fn is_open(&self, room: i64) -> Option<bool> {
        let answer: Value = self.call("mod_bigbluebuttonbn_can_join", &[param("cmid", room)]).ok()?;
        answer["can_join"].as_bool()
    }

    /// Доповнює курси завданнями. Стан здачі питає лише для тих, яких немає в `sent`:
    /// здане вже не змінюється, а кожне питання — окремий запит.
    pub fn assignments(&self, courses: &mut [Course], sent: &HashSet<i64>) -> Reply<()> {
        if courses.is_empty() {
            return Ok(());
        }
        let ids: Vec<_> = courses.iter().enumerate().map(|(i, c)| param(&format!("courseids[{i}]"), c.id)).collect();
        let raw: RawAssignments = self.call("mod_assign_get_assignments", &ids)?;
        let mut found: HashMap<i64, RawAssignment> =
            raw.courses.into_iter().flat_map(|c| c.assignments).map(|a| (a.cmid, a)).collect();
        for module in courses.iter_mut().flat_map(|c| &mut c.sections).flat_map(|s| &mut s.modules) {
            let Some(raw) = found.remove(&module.id) else { continue };
            let mut assignment = Assignment {
                id: raw.id,
                text: plain_text(&raw.intro, 2000),
                files: raw.introattachments.into_iter().filter_map(RawFile::read).collect(),
                due: moment(raw.duedate),
                closes: moment(raw.cutoffdate),
                ..Default::default()
            };
            if !sent.contains(&raw.id) {
                self.submission(&mut assignment)?;
            }
            module.assignment = Some(assignment);
        }
        Ok(())
    }

    fn submission(&self, assignment: &mut Assignment) -> Reply<()> {
        let answer: Reply<Value> =
            self.call("mod_assign_get_submission_status", &[param("assignid", assignment.id)]);
        let answer = match answer {
            // Стан здачі буває закритим; саме завдання від цього не зникає.
            Err(Fault::Other(_)) => return Ok(()),
            other => other?,
        };
        let attempt = &answer["lastattempt"];
        let submission = [&attempt["submission"], &attempt["teamsubmission"]]
            .into_iter()
            .find(|s| s["status"] == "submitted");
        let Some(submission) = submission else { return Ok(()) };
        assignment.sent = moment(submission["timemodified"].as_i64().unwrap_or(0)).map(|t| t.date());
        let list = |value: &Value, name: &str| value[name].as_array().cloned().unwrap_or_default();
        assignment.sent_files = list(submission, "plugins")
            .iter()
            .flat_map(|p| list(p, "fileareas"))
            .flat_map(|a| list(&a, "files"))
            .filter_map(|f| f["filename"].as_str().map(String::from))
            .collect();
        Ok(())
    }

    /// Завантажує файл у папку й повертає його адресу на диску.
    pub fn download(&self, file: &RemoteFile, dir: &Path) -> Reply<PathBuf> {
        let disk = |e: std::io::Error| Fault::Other(format!("Не вдалося записати «{}»: {e}", file.name));
        // Ключ доступу надсилаємо лише самій платформі.
        if !file.url.starts_with(&format!("{}/", self.site)) {
            return Err(Fault::Other(format!("Файл «{}» лежить не на платформі.", file.name)));
        }
        let mark = if file.url.contains('?') { '&' } else { '?' };
        let url = format!("{}{mark}token={}", file.url, self.token);
        let mut response = self.agent.get(&url).call().map_err(failure)?;
        if !response.status().is_success() {
            return Err(Fault::Other(format!("Платформа не віддала файл «{}».", file.name)));
        }
        std::fs::create_dir_all(dir).map_err(disk)?;
        let path = dir.join(&file.name);
        let mut target = std::fs::File::create(&path).map_err(disk)?;
        let mut body = response.body_mut().with_config().limit(MAX_FILE).reader();
        let copied = std::io::copy(&mut body, &mut target);
        drop(target);
        // Замість файлу Moodle може віддати текст помилки, тож звіряємо й розмір.
        match copied {
            Ok(size) if file.size <= 0 || size == file.size as u64 => Ok(path),
            _ => {
                let _ = std::fs::remove_file(&path);
                Err(Fault::Other(format!("Файл «{}» не завантажився повністю.", file.name)))
            }
        }
    }
}

fn param(name: &str, value: i64) -> (String, String) {
    (name.into(), value.to_string())
}

/// Moodle пише 0 там, де часу не задано.
fn moment(seconds: i64) -> Option<NaiveDateTime> {
    if seconds <= 0 {
        return None;
    }
    DateTime::from_timestamp(seconds, 0).map(|t| t.with_timezone(&Local).naive_local())
}

pub(super) fn day(seconds: i64) -> Option<chrono::NaiveDate> {
    moment(seconds).map(|t| t.date())
}

/// Текст без розмітки HTML. Абзаци лишаються окремими рядками.
pub fn plain_text(html: &str, limit: usize) -> String {
    static BREAK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<br\s*/?>|</(p|div|li|h\d|tr)>").unwrap());
    static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[a-zA-Z/!][^>]*>").unwrap());
    let html = html.replace(['\n', '\r'], " ");
    let text = BREAK.replace_all(&html, "\n");
    let mut text = TAG.replace_all(&text, "").into_owned();
    for (code, sign) in [("&nbsp;", " "), ("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&#039;", "'"), ("&#39;", "'"), ("&amp;", "&")] {
        text = text.replace(code, sign);
    }
    let lines: Vec<String> = text.lines().map(collapse).filter(|l| !l.is_empty()).collect();
    crate::text::shorten(&lines.join("\n"), limit)
}

#[derive(Deserialize)]
struct RawSection {
    id: i64,
    #[serde(default)]
    section: i64,
    #[serde(default)]
    name: String,
    #[serde(default)]
    modules: Vec<RawModule>,
}

#[derive(Deserialize)]
struct RawModule {
    id: i64,
    #[serde(default)]
    name: String,
    modname: String,
    uservisible: Option<bool>,
    url: Option<String>,
    #[serde(default)]
    contents: Option<Vec<RawFile>>,
}

impl RawModule {
    fn read(self) -> Module {
        // У сторінок і посилань теж є «вміст», але це не файли викладача.
        let real = matches!(self.modname.as_str(), "resource" | "folder");
        let contents = self.contents.unwrap_or_default();
        let target = contents.first().filter(|_| self.modname == "url").and_then(|c| c.fileurl.clone());
        let files = if real { contents } else { Vec::new() };
        Module {
            id: self.id,
            name: plain_text(&self.name, 300),
            files: files.into_iter().filter_map(RawFile::read).collect(),
            kind: self.modname,
            url: self.url,
            target,
            assignment: None,
        }
    }
}

#[derive(Deserialize)]
struct RawFile {
    #[serde(rename = "type")]
    kind: Option<String>,
    filename: Option<String>,
    fileurl: Option<String>,
    filesize: Option<i64>,
    timemodified: Option<i64>,
}

impl RawFile {
    fn read(self) -> Option<RemoteFile> {
        if self.kind.is_some_and(|k| k != "file") {
            return None;
        }
        Some(RemoteFile {
            // Ім'я з мережі стає іменем на диску, тож у ньому не може бути шляху.
            name: linkable_name(&self.filename?),
            size: self.filesize.unwrap_or(0),
            changed: self.timemodified.unwrap_or(0),
            url: self.fileurl?,
        })
    }
}

#[derive(Deserialize)]
struct RawAssignments {
    courses: Vec<RawAssignmentCourse>,
}

#[derive(Deserialize)]
struct RawAssignmentCourse {
    assignments: Vec<RawAssignment>,
}

#[derive(Deserialize)]
struct RawAssignment {
    id: i64,
    cmid: i64,
    #[serde(default)]
    intro: String,
    #[serde(default)]
    introattachments: Vec<RawFile>,
    #[serde(default)]
    duedate: i64,
    #[serde(default)]
    cutoffdate: i64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn site_address_is_cleaned_and_always_encrypted() {
        let good = |s: &str| site_address(s).unwrap();
        assert_eq!(good(" puw.wspa.pl "), "https://puw.wspa.pl");
        assert_eq!(good("http://puw.wspa.pl/login/index.php"), "https://puw.wspa.pl");
        assert_eq!(good("https://uni.edu/moodle/course/view.php?id=5"), "https://uni.edu/moodle");
        assert_eq!(good("https://uni.edu/my/"), "https://uni.edu");
        assert_eq!(good("https://uni.edu/?lang=pl"), "https://uni.edu");
        assert_eq!(good("http://127.0.0.1:80"), "http://127.0.0.1:80");
        for bad in ["", "https://", "ftp://uni.edu", "https://a@uni.edu", "два слова"] {
            assert!(site_address(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn html_becomes_plain_text() {
        assert_eq!(plain_text("<p>Zadanie&nbsp;1 &amp; 2</p><p>x &lt; 5</p>", 100), "Zadanie 1 & 2\nx < 5");
        assert_eq!(plain_text("a < b", 100), "a < b");
    }
}
