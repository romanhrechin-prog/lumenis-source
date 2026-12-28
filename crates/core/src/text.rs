//! Порівняння назв, написаних трохи по-різному.

fn plain(c: char) -> char {
    match c {
        'ą' => 'a',
        'ć' => 'c',
        'ę' => 'e',
        'ł' => 'l',
        'ń' => 'n',
        'ó' => 'o',
        'ś' => 's',
        'ź' | 'ż' => 'z',
        _ => c,
    }
}

/// Нижній регістр, без польських діакритичних знаків і зайвих символів.
/// У файлі той самий курс буває і «Wstep do inzynierii», і «Wstęp do inżynierii».
pub fn fold(s: &str) -> String {
    let folded: String = s
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { plain(c) } else { ' ' })
        .collect();
    folded.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Скільки в назві польських літер: варіант, де їх більше, написано правильніше.
pub fn diacritics(s: &str) -> usize {
    s.to_lowercase().chars().filter(|&c| plain(c) != c).count()
}

pub fn collapse(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Обрізає до `max` знаків і ставить «…».
pub fn shorten(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let cut: String = s.chars().take(max).collect();
    format!("{}…", cut.trim_end())
}

/// Рядок Markdown без найпомітнішої розмітки, для списків і пошуку.
pub fn plain_line(line: &str) -> String {
    let line = line.trim().trim_start_matches(['#', '>', ' ']);
    let line = ["- [ ] ", "- [x] ", "- ", "* "]
        .iter()
        .find_map(|mark| line.strip_prefix(mark))
        .unwrap_or(line);
    collapse(&without_links(line).replace(['*', '`', '$'], ""))
}

/// `[[Файл|Підпис]]` стає підписом або назвою, а вставлене `![[файл]]` зникає.
fn without_links(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some((before, link)) = rest.split_once("[[") {
        let Some((link, after)) = link.split_once("]]") else { break };
        match before.strip_suffix('!') {
            Some(before) => out.push_str(before),
            None => {
                out.push_str(before);
                out.push_str(link.split_once('|').map_or(link, |(_, label)| label));
            }
        }
        rest = after;
    }
    out + rest
}

/// Перший змістовний рядок: не заголовок і не розмітка.
pub fn excerpt(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.starts_with('#') && !l.starts_with("```") && !l.starts_with("---"))
        .map(plain_line)
        .find(|l| l.chars().any(char::is_alphanumeric))
        .map_or(String::new(), |l| shorten(&l, 140))
}

/// Слова пошукового запиту. Порожньо, якщо шукати нічого.
pub fn words(query: &str) -> Vec<String> {
    fold(query).split(' ').filter(|w| !w.is_empty()).map(String::from).collect()
}

/// Чи є в тексті всі слова, байдуже в якому порядку.
pub fn matches(text: &str, words: &[String]) -> bool {
    let text = fold(text);
    words.iter().all(|w| text.contains(w.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excerpt_is_the_first_readable_line() {
        let text = "## Ідея\n![[граф.png]]\n- **Див.** [[02 Blender|Blender]] і [[Графи]] $x$\nдалі";
        assert_eq!(excerpt(text), "Див. Blender і Графи x");
        assert_eq!(plain_line("масив a[[1]"), "масив a[[1]");
        assert_eq!(excerpt("# Лише заголовок\n```"), "");
    }
}
