//! Оцінки з журналу курсу. Moodle рахує все балами, а в Lumenis оцінка — це шкала 2–5,
//! відсотки або «Pozytywna» чи «Negatywna».

use crate::moodle::client::{day, plain_text};
use crate::store::Unit;
use crate::text::fold;
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

/// Оцінка без назви й дати.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Mark {
    pub unit: Unit,
    pub value: f64,
}

impl Mark {
    /// Запис, за яким видно, чи змінилася оцінка.
    pub fn stamp(&self) -> String {
        format!("{} {}", self.unit.id(), (self.value * 100.0).round() / 100.0)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RemoteGrade {
    pub id: i64,
    pub title: String,
    /// Завдання платформи, за яке її поставлено.
    pub assignment: Option<i64>,
    pub mark: Mark,
    pub date: Option<NaiveDate>,
    /// Не видно, бали це чи оцінка у шкалі 2–5.
    pub unsure: bool,
}

#[derive(Deserialize)]
pub(super) struct Report {
    #[serde(default)]
    usergrades: Vec<Journal>,
}

#[derive(Deserialize)]
struct Journal {
    #[serde(default)]
    gradeitems: Vec<Item>,
}

#[derive(Deserialize)]
struct Item {
    id: i64,
    itemname: Option<String>,
    #[serde(default)]
    itemtype: String,
    itemmodule: Option<String>,
    iteminstance: Option<i64>,
    scaleid: Option<i64>,
    graderaw: Option<f64>,
    gradeformatted: Option<String>,
    #[serde(default)]
    grademin: f64,
    grademax: Option<f64>,
    gradedategraded: Option<i64>,
    gradedatesubmitted: Option<i64>,
}

impl Report {
    pub(super) fn read(self) -> Vec<RemoteGrade> {
        self.usergrades.into_iter().flat_map(|u| u.gradeitems).filter_map(Item::read).collect()
    }
}

impl Item {
    fn read(self) -> Option<RemoteGrade> {
        // Підсумок курсу Moodle рахує сам, а «Frekwencja» — це присутність, а не оцінка.
        let module = self.itemmodule.as_deref().unwrap_or_default();
        if !matches!(self.itemtype.as_str(), "mod" | "manual") || module == "attendance" {
            return None;
        }
        let title = plain_text(self.itemname.as_deref()?, 200);
        let (mark, unsure) = self.mark(module == "quiz")?;
        Some(RemoteGrade {
            id: self.id,
            title: Some(title).filter(|t| !t.is_empty())?,
            assignment: self.iteminstance.filter(|_| module == "assign"),
            mark,
            date: [self.gradedategraded, self.gradedatesubmitted].into_iter().flatten().find_map(day),
            unsure,
        })
    }

    /// Другим — чи є сумнів, що це означає.
    fn mark(&self, quiz: bool) -> Option<(Mark, bool)> {
        let raw = self.graderaw?;
        let written = plain_text(self.gradeformatted.as_deref().unwrap_or_default(), 60);
        if self.scaleid.is_some_and(|id| id > 0) {
            return in_words(&written).map(|mark| (mark, false));
        }
        let max = self.grademax.filter(|max| *max > self.grademin)?;
        let percent = ((raw - self.grademin) / (max - self.grademin) * 100.0).clamp(0.0, 100.0);
        let percent = Mark { unit: Unit::Percent, value: (percent * 100.0).round() / 100.0 };
        let scale = Mark { unit: Unit::Scale, value: raw };
        Some(match is_scale(raw) && !quiz {
            true if max == 5.0 => (scale, false),
            // Завдання «зі 100 балів», за яке викладач поставив 4,5: навряд чи це 4,5 %.
            true if max == 100.0 => (scale, true),
            _ => (percent, false),
        })
    }
}

fn is_scale(value: f64) -> bool {
    [2.0, 3.0, 3.5, 4.0, 4.5, 5.0].contains(&value)
}

/// Оцінка зі списку слів, який склав викладач: «Zaliczone», «bardzo dobry», «4,5».
fn in_words(text: &str) -> Option<Mark> {
    let number = text.trim().replace(',', ".").parse().ok().filter(|v| is_scale(*v));
    if let Some(value) = number {
        return Some(Mark { unit: Unit::Scale, value });
    }
    let text = fold(text);
    let starts = |words: &[&str]| words.iter().any(|w| text.starts_with(w));
    let pass = |value| Some(Mark { unit: Unit::Pass, value });
    if starts(&["niezal", "nie zal", "nzal", "negat", "brak zal", "fail", "not pass"]) {
        pass(0.0)
    } else if starts(&["zal", "pozyt", "pass"]) {
        pass(1.0)
    } else {
        let names = [
            ("niedostateczn", 2.0),
            ("dostateczny plus", 3.5),
            ("dostateczn", 3.0),
            ("dobry plus", 4.5),
            ("dobr", 4.0),
            ("bardzo dobr", 5.0),
        ];
        names.iter().find(|(name, _)| text.starts_with(name)).map(|(_, value)| Mark { unit: Unit::Scale, value: *value })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn read(item: serde_json::Value) -> Option<(String, bool)> {
        let mut full = json!({"id": 1, "itemname": "Kolokwium", "itemtype": "mod", "itemmodule": "assign", "grademin": 0});
        full.as_object_mut().unwrap().extend(item.as_object().unwrap().clone());
        let report: Report = serde_json::from_value(json!({"usergrades": [{"gradeitems": [full]}]})).unwrap();
        report.read().pop().map(|g| (g.mark.stamp(), g.unsure))
    }

    #[test]
    fn points_become_marks_or_percents() {
        let some = |text: &str, unsure| Some((text.to_string(), unsure));
        assert_eq!(read(json!({"graderaw": 4.5, "grademax": 5})), some("scale 4.5", false));
        assert_eq!(read(json!({"graderaw": 1, "grademax": 5})), some("percent 20", false));
        assert_eq!(read(json!({"graderaw": 5, "grademax": 5, "itemmodule": "quiz"})), some("percent 100", false));
        assert_eq!(read(json!({"graderaw": 17, "grademax": 21})), some("percent 80.95", false));
        assert_eq!(read(json!({"graderaw": 4, "grademax": 100})), some("scale 4", true));
        assert_eq!(read(json!({"graderaw": 87, "grademax": 100})), some("percent 87", false));
    }

    #[test]
    fn words_of_a_scale_are_understood() {
        let word = |text: &str| read(json!({"graderaw": 2, "scaleid": 3, "gradeformatted": text})).map(|(mark, _)| mark);
        assert_eq!(word("Zaliczone").as_deref(), Some("pass 1"));
        assert_eq!(word("niezaliczone").as_deref(), Some("pass 0"));
        assert_eq!(word("dobry plus").as_deref(), Some("scale 4.5"));
        assert_eq!(word("bardzo dobry").as_deref(), Some("scale 5"));
        assert_eq!(word("3,5").as_deref(), Some("scale 3.5"));
        assert_eq!(word("Wykonano częściowo"), None);
    }

    #[test]
    fn attendance_totals_and_empty_rows_are_not_grades() {
        assert_eq!(read(json!({"graderaw": 90, "grademax": 100, "itemmodule": "attendance"})), None);
        assert_eq!(read(json!({"graderaw": 90, "grademax": 100, "itemtype": "course"})), None);
        assert_eq!(read(json!({"graderaw": null, "grademax": 100})), None);
    }
}
