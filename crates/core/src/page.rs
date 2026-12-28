//! Сторінка теми: файл .md із назвою першим рядком і розділами `## …`.
//!
//! Назва живе в базі й лише дублюється у файлі, щоб він читався сам по собі
//! (наприклад, в Obsidian). Решта тексту належить користувачеві.
//! Нотатка влаштована так само, лише без обов'язкових розділів.

use crate::lang::Lang;
use crate::text::fold;
use serde::Deserialize;
use std::sync::LazyLock;

/// Відомий розділ сторінки теми. Той самий список читає `src/editor/sections.ts`.
#[derive(Deserialize)]
struct Section {
    uk: String,
    en: String,
    pl: String,
    /// Є в початковому шаблоні.
    standard: bool,
    /// Під заголовком застосунок показує файли або завдання.
    #[serde(default)]
    block: bool,
    /// Є на кожній сторінці теми.
    #[serde(default)]
    required: bool,
}

static SECTIONS: LazyLock<Vec<Section>> =
    LazyLock::new(|| serde_json::from_str(include_str!("sections.json")).expect("правильний список розділів"));

impl Section {
    fn name(&self, lang: Lang) -> &str {
        lang.pick(&self.uk, &self.en, &self.pl)
    }

    fn is(&self, title: &str) -> bool {
        [&self.uk, &self.en, &self.pl].iter().any(|name| *name == title)
    }
}

pub fn default_template(lang: Lang) -> String {
    let mut text = String::new();
    for section in SECTIONS.iter().filter(|s| s.standard) {
        // Під розділами з блоками застосунку місце для тексту не потрібне.
        let space = if section.block { "" } else { "\n" };
        text += &format!("## {}\n\n{space}", section.name(lang));
    }
    format!("{}\n\n", text.trim_end())
}

/// Властивості Obsidian на початку файлу (`---` … `---`), якщо вони є, і решта.
fn split_properties(text: &str) -> (&str, &str) {
    if let Some(rest) = text.strip_prefix("---\n") {
        if let Some(end) = rest.find("\n---\n") {
            return text.split_at("---\n".len() + end + "\n---\n".len());
        }
    }
    ("", text)
}

/// Текст нотатки без властивостей і назви.
pub fn text(file: &str) -> String {
    let file = file.replace("\r\n", "\n");
    let text = split_properties(&file).1.trim_start_matches('\n');
    normalize(match text.strip_prefix("# ") {
        Some(rest) => rest.split_once('\n').map_or("", |(_, body)| body),
        None => text,
    })
}

/// Текст сторінки теми без властивостей і назви, з усіма обов'язковими розділами.
pub fn body(file: &str) -> String {
    complete(&text(file))
}

/// Вигляд, у якому текст повернеться з файлу після запису.
pub fn normalize(text: &str) -> String {
    text.replace("\r\n", "\n").trim_start_matches('\n').to_string()
}

/// Повертає обов'язкові розділи, якщо їх видалили поза застосунком.
pub fn complete(body: &str) -> String {
    let mut body = normalize(body);
    for section in SECTIONS.iter().filter(|s| s.required) {
        if !has_section(&body, section) {
            let text = body.trim_end().len();
            body.truncate(text);
            if !body.is_empty() {
                body.push_str("\n\n");
            }
            body.push_str(&format!("## {}\n\n", section.name(Lang::current())));
        }
    }
    body
}

fn has_section(body: &str, section: &Section) -> bool {
    let mut code = false;
    body.lines().any(|line| {
        if line.trim_start().starts_with("```") {
            code = !code;
        }
        !code && line.strip_prefix("## ").is_some_and(|title| section.is(title.trim()))
    })
}

/// Збирає файл теми. `previous` — попередній вміст, з якого беруться властивості.
pub fn file(previous: &str, title: &str, body: &str) -> String {
    note(previous, title, &complete(body))
}

/// Збирає файл нотатки; властивості теж беруться з `previous`.
pub fn note(previous: &str, title: &str, text: &str) -> String {
    let previous = previous.replace("\r\n", "\n");
    format!("{}# {title}\n\n{}", split_properties(&previous).0, normalize(text))
}

/// Прибирає `#`, пробіли й повтори, щоб теги читав і Obsidian.
pub fn clean_tags<S: AsRef<str>>(tags: &[S]) -> Vec<String> {
    let mut clean: Vec<String> = Vec::new();
    for tag in tags {
        let tag: String = tag
            .as_ref()
            .chars()
            .filter(|c| c.is_alphanumeric() || "_-/".contains(*c))
            .collect();
        if !tag.trim_matches('-').is_empty() && !clean.iter().any(|t| fold(t) == fold(&tag)) {
            clean.push(tag);
        }
    }
    clean
}

/// Рядки властивостей, що описують теги: `tags: …` і список `- …` під ним.
fn tag_lines(properties: &[&str]) -> std::ops::Range<usize> {
    let Some(start) = properties.iter().position(|l| l.starts_with("tags:")) else { return 0..0 };
    let more = properties[start + 1..]
        .iter()
        .take_while(|l| l.starts_with([' ', '\t']) || l.starts_with("- "))
        .count();
    start..start + 1 + more
}

/// Теги з властивостей: `tags: [a, b]`, `tags: a, b` або список рядками.
pub fn tags(file: &str) -> Vec<String> {
    let file = file.replace("\r\n", "\n");
    let lines: Vec<&str> = split_properties(&file).0.lines().collect();
    let found: Vec<&str> = lines[tag_lines(&lines)]
        .iter()
        .flat_map(|l| l.strip_prefix("tags:").unwrap_or(l).trim().trim_start_matches("- ").split(','))
        .collect();
    clean_tags(&found)
}

/// Той самий файл з іншими тегами. Решта властивостей не змінюється.
pub fn with_tags(file: &str, tags: &[String]) -> String {
    let file = file.replace("\r\n", "\n");
    let (properties, rest) = split_properties(&file);
    let mut lines: Vec<&str> = properties.lines().collect();
    if lines.is_empty() {
        lines = vec!["---", "---"];
    }
    let old = tag_lines(&lines);
    let line = format!("tags: [{}]", tags.join(", "));
    let at = if old.is_empty() { 1..1 } else { old };
    lines.splice(at, (!tags.is_empty()).then_some(line.as_str()));
    if lines.len() == 2 {
        return rest.to_string();
    }
    format!("{}\n{rest}", lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_text_reads_back_the_same() {
        for text in [&default_template(Lang::Uk), "", "\n\n# Свій заголовок\nтекст", "a\r\nb  \n\n\n"] {
            let written = file("", "Назва", text);
            assert!(written.starts_with("# Назва\n\n"));
            assert_eq!(body(&written), complete(text));
        }
    }

    #[test]
    fn required_sections_come_back() {
        let text = complete("## Конспект\nабв\n```\n## Матеріали\n```\n");
        assert_eq!(
            text,
            "## Конспект\nабв\n```\n## Матеріали\n```\n\n## Матеріали\n\n## Виконане завдання\n\n"
        );
    }

    #[test]
    fn sections_are_known_in_every_language() {
        for lang in [Lang::Uk, Lang::En, Lang::Pl] {
            let template = default_template(lang);
            assert_eq!(complete(&template), template);
        }
        assert!(default_template(Lang::Pl).starts_with("## Cel tematu\n\n\n## "));
        assert!(default_template(Lang::Uk).contains("## Виконане завдання\n\n## Питання для самоперевірки\n\n"));
    }

    #[test]
    fn obsidian_properties_survive() {
        let old = "---\ntags: [maski]\n---\n# Стара\n\nтекст";
        assert!(body(old).starts_with("текст\n\n## Матеріали"));
        assert!(file(old, "Нова", "інше").starts_with("---\ntags: [maski]\n---\n# Нова\n\nінше"));
    }

    #[test]
    fn tags_are_read_and_replaced() {
        for block in ["tags: [лекція, \"#графи\"]", "tags: лекція, графи", "tags:\n  - лекція\n  - графи"] {
            let file = format!("---\naliases: [x]\n{block}\ncssclass: y\n---\n# Назва\n\nтекст");
            assert_eq!(tags(&file), ["лекція", "графи"]);
            let changed = with_tags(&file, &["іспит".into()]);
            assert_eq!(
                changed,
                "---\naliases: [x]\ntags: [іспит]\ncssclass: y\n---\n# Назва\n\nтекст"
            );
        }
        let plain = "# Назва\n\nтекст\n---\n";
        assert!(tags(plain).is_empty());
        let tagged = with_tags(plain, &["а".into(), "б".into()]);
        assert_eq!(tags(&tagged), ["а", "б"]);
        assert_eq!(with_tags(&tagged, &[]), plain);
        assert_eq!(clean_tags(&["#Іспит", "іспит", "два слова", "#", "a/b"]), ["Іспит", "дваслова", "a/b"]);
    }
}
