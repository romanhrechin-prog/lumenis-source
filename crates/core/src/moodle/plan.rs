//! Порівняння курсу на платформі з предметом у Lumenis.
//!
//! Правила такі самі, як під час ведення предмета вручну: розділ курсу — це тема одного
//! заняття; на лекції файли йдуть у матеріали теми, на інших заняттях файл з умовою стає
//! завданням, а скринька для робіт дає йому термін і стан здачі. Записи користувача мають
//! перевагу: їх лише доповнюємо.

use super::marks::{Mark, RemoteGrade};
use super::titles::{clean, date, is_exam, is_exercise, is_placeholder, is_plain_box, is_shelf, lesson_number, stem};
use super::{Assignment, Course, Module, RemoteFile, Section};
use crate::text::fold;
use chrono::{NaiveDate, NaiveDateTime};
use serde::Serialize;
use std::collections::{HashMap, HashSet};

/// Предмет таким, як він записаний у Lumenis.
#[derive(Debug, Clone, Default)]
pub struct Local {
    pub kind: String,
    /// Початок і кінець семестру.
    pub semester: (NaiveDate, NaiveDate),
    /// Дні занять за розкладом, без повторів.
    pub lessons: Vec<NaiveDate>,
    pub topics: Vec<LocalTopic>,
    pub tasks: Vec<LocalTask>,
    pub files: Vec<LocalFile>,
    pub grades: Vec<LocalGrade>,
    /// Ключ елемента платформи → що з ним уже зроблено.
    pub known: HashMap<String, Known>,
}

#[derive(Debug, Clone)]
pub struct LocalTopic {
    pub id: i64,
    pub number: i64,
    pub title: String,
    pub date: Option<NaiveDate>,
}

#[derive(Debug, Clone)]
pub struct LocalTask {
    pub id: i64,
    pub topic: Option<i64>,
    pub title: String,
    /// «2026-10-05 21:15», «2026-10-05» або порожньо.
    pub due: String,
    pub done: bool,
}

#[derive(Debug, Clone)]
pub struct LocalFile {
    pub topic: Option<i64>,
    /// Завдання, умовою якого є файл.
    pub task: Option<i64>,
    /// Робота користувача, а не файл викладача.
    pub work: bool,
    pub name: String,
    pub size: i64,
}

#[derive(Debug, Clone)]
pub struct LocalGrade {
    pub id: i64,
    pub task: Option<i64>,
    pub title: String,
    pub mark: Mark,
    pub date: NaiveDate,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Known {
    pub topic: Option<i64>,
    pub task: Option<i64>,
    pub grade: Option<i64>,
    pub value: String,
}

impl Known {
    pub fn declined(&self) -> bool {
        self.topic.is_none() && self.task.is_none() && self.grade.is_none()
    }
}

/// Тема чи завдання: наявні або ті, що створить інша зміна з цим ключем.
#[derive(Debug, Clone, PartialEq)]
pub enum Place {
    Existing(i64),
    New(String),
}

#[derive(Debug, Clone)]
pub enum Action {
    Topic { number: i64, title: String, date: Option<NaiveDate> },
    Rename { topic: i64, title: String },
    Material { topic: Place, file: RemoteFile },
    Task { topic: Option<Place>, task: NewTask },
    TaskFile { task: i64, file: RemoteFile },
    Due { task: i64, due: NaiveDateTime },
    Done { task: i64, on: NaiveDate },
    Grade { task: Option<Place>, title: String, mark: Mark, date: NaiveDate },
    Regrade { grade: i64, mark: Mark },
}

#[derive(Debug, Clone)]
pub struct NewTask {
    pub title: String,
    pub text: String,
    pub files: Vec<RemoteFile>,
    pub due: Option<NaiveDateTime>,
    pub sent: Option<NaiveDate>,
}

/// Одна зміна, яку користувач може прийняти або відхилити.
#[derive(Debug, Clone)]
pub struct Change {
    pub key: String,
    pub action: Action,
    /// Чи варто приймати її без питання.
    pub suggested: bool,
    /// Що записати про елементи платформи, коли зміну прийнято або відхилено.
    pub marks: Vec<(String, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ChangeKind {
    Topic,
    Rename,
    Material,
    Task,
    File,
    Due,
    Done,
    Grade,
    Regrade,
}

impl Action {
    pub fn kind(&self) -> ChangeKind {
        match self {
            Action::Topic { .. } => ChangeKind::Topic,
            Action::Rename { .. } => ChangeKind::Rename,
            Action::Material { .. } => ChangeKind::Material,
            Action::Task { .. } => ChangeKind::Task,
            Action::TaskFile { .. } => ChangeKind::File,
            Action::Due { .. } => ChangeKind::Due,
            Action::Done { .. } => ChangeKind::Done,
            Action::Grade { .. } => ChangeKind::Grade,
            Action::Regrade { .. } => ChangeKind::Regrade,
        }
    }

    pub fn files(&self) -> &[RemoteFile] {
        match self {
            Action::Material { file, .. } | Action::TaskFile { file, .. } => std::slice::from_ref(file),
            Action::Task { task, .. } => &task.files,
            _ => &[],
        }
    }

    /// Ключ нової теми, без якої ця зміна не має куди записатися.
    pub fn parent(&self) -> Option<&str> {
        match self {
            Action::Material { topic: Place::New(key), .. } | Action::Task { topic: Some(Place::New(key)), .. } => {
                Some(key)
            }
            _ => None,
        }
    }
}

#[derive(Debug, Default)]
pub struct Plan {
    pub changes: Vec<Change>,
    /// Елементи, які вже є в Lumenis: їх лише запам'ятовуємо.
    pub matched: Vec<(String, Known)>,
    /// Файли, для яких не видно, до якого заняття вони належать.
    pub unplaced: Vec<String>,
}

pub fn stamp(due: NaiveDateTime) -> String {
    due.format("%Y-%m-%d %H:%M").to_string()
}

/// Файл разом з елементом курсу, у якому він лежить.
struct Item {
    key: String,
    /// Назва елемента: у ній частіше видно, що це завдання.
    label: String,
    file: RemoteFile,
}

struct Slot {
    name: String,
    assignment: Assignment,
    files: Vec<Item>,
}

/// Те, що має стати однією темою.
struct Unit {
    key: String,
    title: String,
    number: i64,
    date: Option<NaiveDate>,
    /// Дату написав викладач, а не взято з розкладу за номером.
    dated: bool,
    items: Vec<Item>,
    slots: Vec<Slot>,
    /// Відбулося заняття, навіть якщо викладач нічого не виклав.
    held: bool,
}

pub fn plan(course: &Course, local: &Local, now: NaiveDateTime) -> Plan {
    let mut planner = Planner { local, now, plan: Plan::default(), claimed: HashMap::new() };
    let (mut units, loose) = planner.units(course);
    let topics = planner.match_topics(&units);
    let mut taken: HashSet<i64> = local.topics.iter().map(|t| t.number).collect();
    let mut shift = 0;
    for unit in &mut units {
        let topic = match topics.get(&unit.key) {
            Some(Some(id)) => local.topics.iter().find(|t| t.id == *id),
            // Від теми відмовилися: повертаємося до неї, лише коли в розділі з'явилося щось нове.
            Some(None) if !planner.has_news(unit) => continue,
            Some(None) => None,
            None => None,
        };
        let place = match topic {
            Some(topic) => {
                shift = topic.number - unit.number;
                planner.keep_topic(unit, topic);
                Place::Existing(topic.id)
            }
            None => {
                if unit.items.is_empty() && unit.slots.is_empty() && !unit.held {
                    continue;
                }
                // Номер у самій назві («Lab 10») точніший за місце розділу в курсі.
                let own = lesson_number(&unit.title).filter(|n| !taken.contains(n));
                let mut number = own.unwrap_or_else(|| (unit.number + shift).max(1));
                while !taken.insert(number) {
                    number += 1;
                }
                if !unit.dated {
                    unit.date = planner.lesson(number);
                }
                planner.new_topic(unit, number);
                Place::New(unit.key.clone())
            }
        };
        let day = topic.map_or(unit.date, |t| t.date);
        planner.contents(std::mem::take(&mut unit.items), std::mem::take(&mut unit.slots), Some(place), &unit.title, day);
    }
    for slot in loose {
        let title = slot.name.clone();
        planner.contents(Vec::new(), vec![slot], None, &title, None);
    }
    planner.suggest_topics();
    planner.grades(course);
    planner.plan
}

struct Planner<'a> {
    local: &'a Local,
    now: NaiveDateTime,
    plan: Plan,
    /// Локальний файл → файл платформи, якому він уже відповідає.
    claimed: HashMap<usize, (String, i64)>,
}

fn items(module: &Module) -> Vec<Item> {
    module
        .files
        .iter()
        .map(|file| Item {
            key: format!("file:{}:{}", module.id, file.name),
            label: module.name.clone(),
            file: file.clone(),
        })
        .collect()
}

fn as_slot(module: &Module) -> Option<Slot> {
    let assignment = module.assignment.clone()?;
    let files = assignment
        .files
        .iter()
        .map(|file| Item {
            key: format!("file:{}:{}", module.id, file.name),
            label: module.name.clone(),
            file: file.clone(),
        })
        .collect();
    Some(Slot { name: module.name.clone(), assignment, files })
}

impl Planner<'_> {
    /// Ділить курс на заняття. Другим повертає завдання, які до занять не прив'язані.
    fn units(&mut self, course: &Course) -> (Vec<Unit>, Vec<Slot>) {
        let (start, end) = self.local.semester;
        let mut sections: Vec<&Section> = course.sections.iter().filter(|s| s.number > 0).collect();
        sections.sort_by_key(|s| s.number);
        let mut units = Vec::new();
        for section in sections.iter().filter(|s| !is_shelf(&s.name) && !is_exam(&s.name)) {
            let day = date(&section.name);
            // Курс лишився з минулого року разом зі старими заняттями.
            if day.is_some_and(|d| d < start || d > end) {
                continue;
            }
            let mut title = clean(&section.name);
            let mut found = Vec::new();
            for item in section.modules.iter().flat_map(items) {
                let same = |i: &Item| i.file.name == item.file.name && i.file.size == item.file.size;
                if !found.iter().any(same) {
                    found.push(item);
                }
            }
            let slots: Vec<Slot> = section.modules.iter().filter_map(as_slot).collect();
            let met = section.modules.iter().any(|m| matches!(m.kind.as_str(), "bigbluebuttonbn" | "attendance"));
            let held = met && (day.is_some() || !is_placeholder(&title));
            if let ([only], true) = (slots.as_slice(), is_placeholder(&title)) {
                if self.local.kind != "lecture" && !is_plain_box(&only.name) {
                    title = clean(&only.name);
                }
            }
            let short = ["zadania", "ćwiczenia"]
                .iter()
                .find_map(|w| title.strip_suffix(w)?.trim_end().strip_suffix(['-', '–']))
                .map(|t| t.trim_end().to_string());
            units.push(Unit {
                key: format!("section:{}", section.id),
                title: short.filter(|t| !t.is_empty()).unwrap_or(title),
                number: section.number,
                date: day.or_else(|| self.lesson(section.number)),
                dated: day.is_some(),
                items: found,
                slots,
                held,
            });
        }
        let loose = self.shelves(&sections, &mut units);
        (units, loose)
    }

    /// Розкладає по заняттях розділи на зразок «Zadania» і «Rozwiązania»: номер є в назвах файлів.
    fn shelves(&mut self, sections: &[&Section], units: &mut Vec<Unit>) -> Vec<Slot> {
        let mut loose = Vec::new();
        let first = units.len();
        for module in sections.iter().filter(|s| is_shelf(&s.name)).flat_map(|s| &s.modules) {
            for item in items(module) {
                let number = lesson_number(&item.label).or_else(|| lesson_number(stem(&item.file.name)));
                match number {
                    Some(number) => self.unit(units, number).items.push(item),
                    None if self.local.known.contains_key(&item.key) => {}
                    None => self.plan.unplaced.push(item.file.name),
                }
            }
            if let Some(slot) = as_slot(module) {
                match lesson_number(&slot.name) {
                    Some(number) => self.unit(units, number).slots.push(slot),
                    None => loose.push(slot),
                }
            }
        }
        units[first..].sort_by_key(|u| u.number);
        loose
    }

    fn unit<'u>(&self, units: &'u mut Vec<Unit>, number: i64) -> &'u mut Unit {
        let at = units.iter().position(|u| {
            u.key == format!("lesson:{number}") || lesson_number(&u.title) == Some(number)
        });
        let at = at.unwrap_or_else(|| {
            let word = match self.local.kind.as_str() {
                "lecture" => "Wykład",
                "lab" => "Laboratorium",
                "exercise" => "Ćwiczenia",
                _ => "Zajęcia",
            };
            units.push(Unit {
                key: format!("lesson:{number}"),
                title: format!("{word} {number}"),
                number,
                date: self.lesson(number),
                dated: false,
                items: Vec::new(),
                slots: Vec::new(),
                held: false,
            });
            units.len() - 1
        });
        &mut units[at]
    }

    /// День заняття за його порядковим номером.
    fn lesson(&self, number: i64) -> Option<NaiveDate> {
        self.local.lessons.get(usize::try_from(number).ok()?.checked_sub(1)?).copied()
    }

    /// Яким темам уже відповідають розділи. `None` у значенні — від теми відмовилися.
    fn match_topics(&self, units: &[Unit]) -> HashMap<String, Option<i64>> {
        let local = self.local;
        let mut found: HashMap<String, Option<i64>> = HashMap::new();
        let mut used = HashSet::new();
        for unit in units {
            if let Some(known) = local.known.get(&unit.key) {
                found.insert(unit.key.clone(), known.topic);
                used.extend(known.topic);
            }
        }
        for unit in units {
            if found.contains_key(&unit.key) {
                continue;
            }
            let title = fold(&unit.title);
            let same = local.topics.iter().find(|t| {
                !used.contains(&t.id)
                    && (fold(&clean(&t.title)) == title
                        || unit.key.starts_with("lesson:") && {
                            let start: String = fold(&t.title);
                            lesson_number(&start) == Some(unit.number)
                        })
            });
            if let Some(topic) = same {
                found.insert(unit.key.clone(), Some(topic.id));
                used.insert(topic.id);
            }
        }
        for unit in units {
            if found.contains_key(&unit.key) {
                continue;
            }
            // Умови завдань надійніші за решту файлів: загальні матеріали курсу часто лежать у першому розділі.
            let attached: Vec<&str> =
                unit.slots.iter().flat_map(|b| &b.files).map(|i| i.file.name.as_str()).collect();
            let shared: Vec<&str> = unit.items.iter().map(|i| i.file.name.as_str()).collect();
            let sent: Vec<&str> =
                unit.slots.iter().flat_map(|b| &b.assignment.sent_files).map(String::as_str).collect();
            let topic = self
                .topic_with(&attached, false)
                .or_else(|| self.topic_with(&shared, false))
                .or_else(|| self.topic_with(&sent, true));
            if let Some(topic) = topic {
                found.insert(unit.key.clone(), Some(topic));
            }
        }
        found
    }

    /// Тема, у якій найбільше цих файлів. Імена на зразок `src.zip`, що є в кількох темах, не рахуються.
    fn topic_with(&self, names: &[&str], work: bool) -> Option<i64> {
        let mut votes: HashMap<i64, usize> = HashMap::new();
        for name in names.iter().map(|n| fold(n)) {
            let homes: HashSet<i64> = self
                .local
                .files
                .iter()
                .filter(|f| f.work == work && fold(&f.name) == name)
                .filter_map(|f| f.topic)
                .collect();
            if let (1, Some(home)) = (homes.len(), homes.iter().next()) {
                *votes.entry(*home).or_default() += 1;
            }
        }
        let number = |id: &i64| self.local.topics.iter().find(|t| t.id == *id).map_or(0, |t| t.number);
        votes.into_iter().max_by_key(|(id, n)| (*n, std::cmp::Reverse(number(id)))).map(|(id, _)| id)
    }

    fn has_news(&self, unit: &Unit) -> bool {
        let slots = unit.slots.iter().map(|s| format!("assign:{}", s.assignment.id));
        unit.items.iter().map(|i| i.key.clone()).chain(slots).any(|key| !self.local.known.contains_key(&key))
    }

    /// Нову тему радимо тоді, коли в ній буде щось корисне: порожню користувач вибирає сам.
    fn suggest_topics(&mut self) {
        let useful: HashSet<String> = self
            .plan
            .changes
            .iter()
            .filter(|c| c.suggested)
            .filter_map(|c| c.action.parent().map(String::from))
            .collect();
        for change in &mut self.plan.changes {
            if let Action::Topic { .. } = change.action {
                change.suggested = useful.contains(&change.key);
            }
        }
    }

    fn keep_topic(&mut self, unit: &Unit, topic: &LocalTopic) {
        let known = self.local.known.get(&unit.key);
        // Викладач дав назву розділу, який раніше звався «Temat 9».
        if known.is_some_and(|k| k.value != unit.title && k.value == topic.title) {
            self.plan.changes.push(Change {
                key: format!("name:{}", unit.key),
                action: Action::Rename { topic: topic.id, title: unit.title.clone() },
                suggested: true,
                marks: Vec::new(),
            });
        }
        let known = Known { topic: Some(topic.id), value: unit.title.clone(), ..Default::default() };
        self.plan.matched.push((unit.key.clone(), known));
    }

    fn new_topic(&mut self, unit: &Unit, number: i64) {
        self.plan.changes.push(Change {
            key: unit.key.clone(),
            action: Action::Topic { number, title: unit.title.clone(), date: unit.date },
            suggested: true,
            marks: vec![(unit.key.clone(), unit.title.clone())],
        });
    }

    fn contents(
        &mut self,
        items: Vec<Item>,
        slots: Vec<Slot>,
        place: Option<Place>,
        title: &str,
        day: Option<NaiveDate>,
    ) {
        let topic = match &place {
            Some(Place::Existing(id)) => Some(*id),
            _ => None,
        };
        let lecture = self.local.kind == "lecture";
        let marked = items.iter().any(|i| is_exercise(&i.label) || is_exercise(stem(&i.file.name)));
        let (mut conditions, mut materials) = (Vec::new(), Vec::new());
        for item in items {
            let exercise = is_exercise(&item.label) || is_exercise(stem(&item.file.name));
            let archive = [".zip", ".rar", ".7z"].iter().any(|e| item.file.name.to_lowercase().ends_with(e));
            let task = self.find(&item, topic).map(|at| self.local.files[at].task);
            // Де файл уже лежить, там він і лишається; решту ділимо за назвою.
            let condition = match task {
                Some(task) => task.is_some(),
                None => !lecture && (exercise || !marked && archive),
            };
            if condition { conditions.push(item) } else { materials.push(item) }
        }
        for item in materials {
            self.material(item, place.as_ref());
        }
        let (own, mut empty): (Vec<Slot>, Vec<Slot>) = slots.into_iter().partition(|b| !b.files.is_empty());
        for mut slot in own {
            let files = std::mem::take(&mut slot.files);
            self.task(files, Some(slot), place.as_ref(), title, day);
        }
        if !conditions.is_empty() && !empty.is_empty() {
            let slot = empty.remove(0);
            self.task(conditions, Some(slot), place.as_ref(), title, day);
        } else {
            for item in conditions {
                self.task(vec![item], None, place.as_ref(), title, day);
            }
        }
        for slot in empty {
            self.task(Vec::new(), Some(slot), place.as_ref(), title, day);
        }
    }

    /// Знаходить файл серед наявних: за назвою, а в тій самій темі ще й за розміром,
    /// бо під час збереження його могли перейменувати.
    fn find(&mut self, item: &Item, topic: Option<i64>) -> Option<usize> {
        let file = &item.file;
        let name = fold(&file.name);
        let same = (file.name.clone(), file.size);
        let extension = |n: &str| n.rsplit('.').next().map(str::to_lowercase);
        let free = |at: usize| self.claimed.get(&at).is_none_or(|by| *by == same);
        // Файл викладача могли скласти й до виконаної роботи.
        let given = |f: &LocalFile| !f.work || f.size > 0 && f.size == file.size && fold(&f.name) == name;
        let files = || self.local.files.iter().enumerate().filter(|(at, f)| given(f) && free(*at));
        let here = |f: &LocalFile| topic.is_some() && f.topic == topic;
        let sized = |f: &LocalFile| f.size > 0 && f.size == file.size && extension(&f.name) == extension(&file.name);
        let found = files()
            .find(|(_, f)| here(f) && sized(f))
            .or_else(|| files().find(|(_, f)| here(f) && fold(&f.name) == name))
            .or_else(|| files().find(|(_, f)| fold(&f.name) == name))
            .map(|(at, _)| at)?;
        self.claimed.insert(found, same);
        Some(found)
    }

    /// `true` — файл новий або викладач його замінив.
    fn is_new(&mut self, item: &Item, topic: Option<i64>) -> bool {
        let value = item.file.changed.to_string();
        if let Some(known) = self.local.known.get(&item.key) {
            return known.value != value && !known.declined();
        }
        let Some(at) = self.find(item, topic) else { return true };
        let file = &self.local.files[at];
        self.plan.matched.push((item.key.clone(), Known { topic: file.topic, task: file.task, value, ..Default::default() }));
        false
    }

    fn material(&mut self, item: Item, place: Option<&Place>) {
        let Some(place) = place else { return };
        let topic = if let Place::Existing(id) = place { Some(*id) } else { None };
        if self.is_new(&item, topic) {
            self.plan.changes.push(Change {
                marks: vec![(item.key.clone(), item.file.changed.to_string())],
                key: item.key,
                action: Action::Material { topic: place.clone(), file: item.file },
                suggested: true,
            });
        }
    }

    fn task(&mut self, items: Vec<Item>, slot: Option<Slot>, place: Option<&Place>, title: &str, day: Option<NaiveDate>) {
        let local = self.local;
        let topic = if let Some(Place::Existing(id)) = place { Some(*id) } else { None };
        let key = slot.as_ref().map(|b| format!("assign:{}", b.assignment.id));
        let known: Vec<&Known> =
            key.iter().chain(items.iter().map(|i| &i.key)).filter_map(|k| local.known.get(k)).collect();
        let matched: Vec<Option<usize>> = items.iter().map(|i| self.find(i, topic)).collect();
        let named = slot.as_ref().filter(|b| !is_plain_box(&b.name)).map(|b| clean(&b.name));
        let task = known
            .iter()
            .find_map(|k| k.task)
            .or_else(|| matched.iter().flatten().find_map(|at| local.files[*at].task))
            .or_else(|| {
                let name = fold(named.as_ref()?);
                local.tasks.iter().find(|t| fold(&t.title) == name && (t.topic == topic || topic.is_none())).map(|t| t.id)
            })
            // Скринька без назви в темі з єдиним завданням — це скринька для нього.
            .or_else(|| {
                let mut here = local.tasks.iter().filter(|t| topic.is_some() && t.topic == topic);
                let only = here.next()?;
                (named.is_none() && slot.is_some() && here.next().is_none()).then_some(only.id)
            })
            .and_then(|id| local.tasks.iter().find(|t| t.id == id));

        // Термін, що минув ще до заняття, лишився від копії торішнього курсу.
        let limits = slot.as_ref().map(|b| &b.assignment);
        let end = limits.and_then(|a| a.closes.or(a.due));
        let due = limits.and_then(|a| a.due).filter(|_| !day.zip(end).is_some_and(|(day, end)| end.date() < day));
        let sent = limits.and_then(|a| a.sent);

        if let Some(task) = task {
            for item in items {
                if self.is_new(&item, topic) {
                    self.plan.changes.push(Change {
                        marks: vec![(item.key.clone(), item.file.changed.to_string())],
                        key: item.key,
                        action: Action::TaskFile { task: task.id, file: item.file },
                        suggested: true,
                    });
                }
            }
            if let Some(key) = key {
                self.progress(task, &key, due, sent);
            }
            return;
        }
        // Завдання видалили або від нього відмовилися.
        if known.iter().any(|k| k.declined()) {
            return;
        }
        let mut marks: Vec<(String, String)> =
            items.iter().map(|i| (i.key.clone(), i.file.changed.to_string())).collect();
        if let Some(key) = &key {
            marks.push((key.clone(), due.map(stamp).unwrap_or_default()));
            if sent.is_some() {
                marks.push((format!("sent:{key}"), String::new()));
            }
        }
        // Уже лежить серед матеріалів теми: завдання для нього не треба, якщо його не здають.
        if slot.is_none() && matched.iter().all(Option::is_some) {
            for item in items {
                self.is_new(&item, topic);
            }
            return;
        }
        let name = match items.as_slice() {
            [only] => stem(&only.file.name).to_string(),
            [first, ..] => named.unwrap_or_else(|| stem(&first.file.name).to_string()),
            [] => match (named, &slot) {
                (Some(name), _) => name,
                (None, Some(slot)) if is_placeholder(title) => clean(&slot.name),
                _ => title.to_string(),
            },
        };
        let ahead = day.is_some_and(|day| day >= self.now.date());
        let expired = !ahead && end.is_some_and(|end| end < self.now);
        self.plan.changes.push(Change {
            key: marks.last().map(|(key, _)| key.replace("sent:", "")).unwrap_or_default(),
            action: Action::Task {
                topic: place.cloned(),
                task: NewTask {
                    title: name,
                    text: limits.map(|a| a.text.clone()).unwrap_or_default(),
                    files: items.into_iter().map(|i| i.file).collect(),
                    due,
                    sent,
                },
            },
            suggested: sent.is_some() || !expired,
            marks,
        });
    }

    /// Термін і стан здачі завдання, яке вже є.
    fn progress(&mut self, task: &LocalTask, key: &str, due: Option<NaiveDateTime>, sent: Option<NaiveDate>) {
        let value = due.map(stamp).unwrap_or_default();
        let known = self.local.known.get(key);
        // Свій термін користувача не чіпаємо; змінюємо лише порожній або той, що прийшов з платформи.
        let ours = task.due.is_empty() || known.is_some_and(|k| k.value == task.due);
        let news = known.is_none_or(|k| k.value != value) && value != task.due;
        match due {
            Some(due) if ours && news => self.plan.changes.push(Change {
                key: format!("due:{key}"),
                action: Action::Due { task: task.id, due },
                suggested: true,
                marks: vec![(key.to_string(), value)],
            }),
            _ => self.plan.matched.push((key.into(), Known { task: Some(task.id), value, ..Default::default() })),
        }
        let sent_key = format!("sent:{key}");
        let Some(on) = sent.filter(|_| !self.local.known.contains_key(&sent_key)) else { return };
        if task.done {
            self.plan.matched.push((sent_key, Known { task: Some(task.id), ..Default::default() }));
        } else {
            self.plan.changes.push(Change {
                key: sent_key.clone(),
                action: Action::Done { task: task.id, on },
                suggested: true,
                marks: vec![(sent_key, String::new())],
            });
        }
    }

    fn grades(&mut self, course: &Course) {
        let local = self.local;
        let start = local.semester.0;
        let mut used: HashSet<i64> = local.known.values().filter_map(|k| k.grade).collect();
        // Завдання може мати лише одну оцінку.
        let mut graded: HashSet<String> = HashSet::new();
        for remote in &course.grades {
            let date = remote.date.unwrap_or(self.now.date());
            // Курс, що триває кілька семестрів, показує й торішні оцінки.
            if date < start {
                continue;
            }
            let key = format!("grade:{}", remote.id);
            let value = remote.mark.stamp();
            if let Some(known) = local.known.get(&key) {
                let old = known.grade.and_then(|id| local.grades.iter().find(|g| g.id == id));
                // Оцінку, яку користувач виправив сам, не чіпаємо.
                if let Some(old) = old.filter(|g| known.value != value && g.mark.stamp() == known.value) {
                    self.plan.changes.push(Change {
                        key: format!("re{key}"),
                        action: Action::Regrade { grade: old.id, mark: remote.mark },
                        suggested: true,
                        marks: vec![(key, value)],
                    });
                }
                continue;
            }
            let (task, title) = self.graded(remote, course);
            let title_key = fold(&title);
            let free = |g: &&LocalGrade| !used.contains(&g.id);
            let same = local
                .grades
                .iter()
                .find(|g| g.task.is_some() && task == g.task.map(Place::Existing))
                .or_else(|| local.grades.iter().filter(free).find(|g| fold(&g.title) == title_key));
            if let Some(same) = same {
                used.insert(same.id);
                self.plan.matched.push((key, Known { grade: Some(same.id), value, ..Default::default() }));
                continue;
            }
            // Можливо, це вона ж, лише записана користувачем під іншою назвою.
            let alike = local.grades.iter().filter(free).any(|g| {
                g.mark.stamp() == value && (g.date - date).num_days().abs() <= 14
            });
            let task = task.filter(|t| graded.insert(format!("{t:?}")));
            self.plan.changes.push(Change {
                action: Action::Grade { task, title, mark: remote.mark, date },
                suggested: !remote.unsure && !alike,
                marks: vec![(key.clone(), value)],
                key,
            });
        }
    }

    /// Завдання, за яке поставлено оцінку, і назва, під якою її записати.
    fn graded(&self, remote: &RemoteGrade, course: &Course) -> (Option<Place>, String) {
        let key = remote.assignment.map(|id| format!("assign:{id}"));
        let existing = key.as_ref().and_then(|key| {
            let matched = self.plan.matched.iter().find(|(k, _)| k == key).and_then(|(_, k)| k.task);
            let changed = self.plan.changes.iter().find_map(|c| match &c.action {
                Action::Due { task, .. } if c.marks.iter().any(|(k, _)| k == key) => Some(*task),
                _ => None,
            });
            matched.or(changed).or_else(|| self.local.known.get(key)?.task)
        });
        if let Some(task) = existing.and_then(|id| self.local.tasks.iter().find(|t| t.id == id)) {
            return (Some(Place::Existing(task.id)), task.title.clone());
        }
        let new = key.and_then(|key| {
            self.plan.changes.iter().find_map(|c| match &c.action {
                Action::Task { task, .. } if c.key == key => Some(task.title.clone()),
                _ => None,
            }.map(|title| (Place::New(key.clone()), title)))
        });
        if let Some((place, title)) = new {
            return (Some(place), title);
        }
        // «Skrzynka odbiorcza» нічого не каже, а розділ, у якому вона стоїть, має назву.
        let section = course.sections.iter().filter(|_| is_plain_box(&remote.title)).find(|s| {
            s.number > 0
                && s.modules.iter().any(|m| m.assignment.as_ref().is_some_and(|a| Some(a.id) == remote.assignment))
        });
        (None, clean(section.map_or(&remote.title, |s| &s.name)))
    }
}
