//! Будова таблиці: рядок днів, рядок груп, колонка годин і злиті клітинки.

use super::Specialization;
use crate::text::{collapse, fold};
use crate::{Error, Result};
use calamine::{open_workbook, Data, DataType, Range, Reader, Xlsx};
use chrono::{NaiveTime, Weekday};
use regex::Regex;
use std::collections::BTreeMap;
use std::path::Path;

const DAYS: [(&str, Weekday); 7] = [
    ("poniedzialek", Weekday::Mon),
    ("wtorek", Weekday::Tue),
    ("sroda", Weekday::Wed),
    ("czwartek", Weekday::Thu),
    ("piatek", Weekday::Fri),
    ("sobota", Weekday::Sat),
    ("niedziela", Weekday::Sun),
];

/// Колонка під днем тижня: «Sztuczna inteligencja», gr. 1.
#[derive(Debug, Clone, PartialEq)]
struct Group {
    name: String,
    sub: Option<String>,
}

impl Group {
    fn parse(text: &str) -> Self {
        let text = text.trim();
        let text = text.strip_prefix("Sp.:").unwrap_or(text);
        let sub = Regex::new(r"(?i)\bgr\.?\s*(\d+)").unwrap();
        Self {
            name: collapse(text.lines().find(|l| !l.trim().is_empty()).unwrap_or("")),
            sub: sub.captures(text).map(|c| c[1].to_string()),
        }
    }

    fn id(&self) -> String {
        let sub = self.sub.as_deref().unwrap_or("");
        format!("{}|{sub}", fold(&self.name))
    }

    fn label(&self) -> String {
        match &self.sub {
            Some(sub) => format!("{} gr.{sub}", self.name),
            None => self.name.clone(),
        }
    }

    /// У п'ятницю колонка спеціалізації одна на обидві її групи,
    /// тому група без номера підходить до будь-якої.
    fn matches(&self, id: &str) -> bool {
        let (name, sub) = id.rsplit_once('|').unwrap_or((id, ""));
        fold(&self.name) == name
            && (sub.is_empty() || self.sub.as_deref().is_none_or(|own| own == sub))
    }
}

/// Клітинка із заняттям: уже відомо день, час і групи.
#[derive(Debug)]
pub struct Cell {
    pub address: String,
    pub text: String,
    pub weekday: Weekday,
    pub start: NaiveTime,
    pub end: NaiveTime,
    groups: Vec<Group>,
}

impl Cell {
    pub fn is_for(&self, specialization: &str) -> bool {
        self.groups.iter().any(|g| g.matches(specialization))
    }

    pub fn shared_with(&self, specialization: &str) -> Vec<String> {
        self.groups
            .iter()
            .filter(|g| !g.matches(specialization))
            .map(Group::label)
            .collect()
    }
}

#[derive(Debug)]
pub struct Grid {
    pub sheet: String,
    pub title: String,
    pub first_year: Option<i32>,
    pub cells: Vec<Cell>,
    pub extras: Vec<String>,
    groups: Vec<Group>,
}

fn text_at(range: &Range<Data>, row: u32, col: u32) -> Option<String> {
    let text = range.get_value((row, col))?.as_string()?;
    (!text.trim().is_empty()).then_some(text)
}

fn address(row: u32, col: u32) -> String {
    let mut letters = String::new();
    let mut n = col + 1;
    while n > 0 {
        letters.insert(0, (b'A' + ((n - 1) % 26) as u8) as char);
        n = (n - 1) / 26;
    }
    format!("{letters}{}", row + 1)
}

impl Grid {
    pub fn open(path: &Path) -> Result<Self> {
        let mut book: Xlsx<_> = open_workbook(path)
            .map_err(|e| Error::new(format!("Не вдалося відкрити файл .xlsx: {e}")))?;
        for sheet in book.sheet_names() {
            let range = book
                .worksheet_range(&sheet)
                .map_err(|e| Error::new(format!("Не вдалося прочитати аркуш «{sheet}»: {e}")))?;
            let merged: Vec<_> = book
                .merge_cells_by_sheet_name(&sheet)
                .map_err(|e| Error::new(format!("Не вдалося прочитати аркуш «{sheet}»: {e}")))?
                .into_iter()
                .map(|d| (d.start, d.end))
                .collect();
            if let Some(grid) = Self::from_range(&sheet, &range, &merged) {
                return Ok(grid);
            }
        }
        Err(Error::new(
            "Це не схоже на файл розкладу: немає рядка з днями тижня або колонки з годинами.",
        ))
    }

    fn from_range(
        sheet: &str,
        range: &Range<Data>,
        merged: &[((u32, u32), (u32, u32))],
    ) -> Option<Self> {
        let (last_row, last_col) = range.end()?;
        // Кінець злитої клітинки; звичайна клітинка закінчується там, де й почалася.
        let region_end = |row, col| {
            merged
                .iter()
                .find(|(start, _)| *start == (row, col))
                .map_or((row, col), |(_, end)| *end)
        };

        let day_at = |row, col| {
            let text = fold(&text_at(range, row, col)?);
            DAYS.iter().find(|(name, _)| *name == text).map(|d| d.1)
        };
        let day_row = (0..=last_row)
            .find(|&row| (0..=last_col).filter(|&c| day_at(row, c).is_some()).count() >= 2)?;

        let mut columns: BTreeMap<u32, (Weekday, Group)> = BTreeMap::new();
        let group_row = region_end(day_row, 0).0 + 1;
        let mut day = None;
        for col in 0..=last_col {
            day = day_at(day_row, col).or(day);
            if let (Some(day), Some(text)) = (day, text_at(range, group_row, col)) {
                columns.insert(col, (day, Group::parse(&text)));
            }
        }

        // «725- 810», «1000-1045», а також «7:25-8:10»
        let slot = Regex::new(r"^\s*(\d{1,2}?)[:.]?(\d{2})\s*[-–]\s*(\d{1,2}?)[:.]?(\d{2})\s*$").unwrap();
        let mut slots: BTreeMap<u32, (NaiveTime, NaiveTime)> = BTreeMap::new();
        for row in group_row + 1..=last_row {
            let Some(text) = text_at(range, row, 0) else { continue };
            let Some(c) = slot.captures(&text) else { continue };
            let time = |h: usize| {
                NaiveTime::from_hms_opt(c[h].parse().ok()?, c[h + 1].parse().ok()?, 0)
            };
            if let (Some(start), Some(end)) = (time(1), time(3)) {
                slots.insert(row, (start, end));
            }
        }
        let last_slot = *slots.keys().next_back()?;

        let mut cells = Vec::new();
        for (&row, &(start, _)) in &slots {
            for (&col, (weekday, _)) in &columns {
                let Some(text) = text_at(range, row, col) else { continue };
                let (end_row, end_col) = region_end(row, col);
                let Some((_, &(_, end))) = slots.range(row..=end_row).next_back() else { continue };
                cells.push(Cell {
                    address: address(row, col),
                    text,
                    weekday: *weekday,
                    start,
                    end,
                    groups: columns
                        .range(col..=end_col)
                        .filter(|(_, (day, _))| day == weekday)
                        .map(|(_, (_, group))| group.clone())
                        .collect(),
                });
            }
        }

        let heading: Vec<String> = (0..day_row)
            .flat_map(|r| (0..=last_col).filter_map(move |c| text_at(range, r, c)))
            .collect();
        let year = Regex::new(r"(20\d{2})\s*/\s*(?:20)?\d{2}").unwrap();
        let first_year = heading
            .iter()
            .find_map(|t| year.captures(t))
            .and_then(|c| c[1].parse().ok());
        let extras = (last_slot + 1..=last_row)
            .flat_map(|r| (0..=last_col).filter_map(move |c| text_at(range, r, c)))
            .flat_map(|t| t.lines().map(collapse).collect::<Vec<_>>())
            .filter(|l| !l.is_empty())
            .collect();

        Some(Self {
            sheet: sheet.to_string(),
            title: heading.first().map(|t| collapse(t)).unwrap_or_default(),
            first_year,
            cells,
            extras,
            groups: columns.into_values().map(|(_, g)| g).collect(),
        })
    }

    /// Усі спеціалізації файлу. Якщо в спеціалізації є групи, показуємо лише їх.
    pub fn specializations(&self) -> Vec<Specialization> {
        let mut found: Vec<Specialization> = Vec::new();
        for group in &self.groups {
            let has_subgroups = self
                .groups
                .iter()
                .any(|g| g.sub.is_some() && fold(&g.name) == fold(&group.name));
            if (group.sub.is_none() && has_subgroups) || found.iter().any(|s| s.id == group.id()) {
                continue;
            }
            found.push(Specialization {
                id: group.id(),
                label: group.label(),
            });
        }
        found
    }
}
