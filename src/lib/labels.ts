import type { Attachment, CalendarEvent, Grade, ImportSummary, Kind, Status, SyncReport, Task } from "./api";
import { daysBetween, short, today } from "./dates";
import { LOCALE, plural, tr } from "./i18n";
import { settings } from "./settings";

type KindNames = Record<Exclude<Kind, "own">, { title: string; short: string; many: string }>;

/** Так типи занять називає університет. */
const POLISH: KindNames = {
  lecture: { title: "Wykład", short: "wykład", many: "Wykłady" },
  lab: { title: "Laboratorium", short: "lab.", many: "Laboratoria" },
  exercise: { title: "Ćwiczenia", short: "ćwiczenia", many: "Ćwiczenia" },
  workshop: { title: "Warsztaty", short: "warsztaty", many: "Warsztaty" },
  language: { title: "Lektorat", short: "lektorat", many: "Lektoraty" },
  other: { title: "Inne", short: "zajęcia", many: "Inne" },
};
const TRANSLATED: KindNames = {
  lecture: { title: tr("Лекція"), short: tr("лекція"), many: tr("Лекції") },
  lab: { title: tr("Лабораторна"), short: tr("лаб."), many: tr("Лабораторні") },
  exercise: { title: tr("Вправи"), short: tr("вправи"), many: tr("Вправи") },
  workshop: { title: tr("Воркшоп"), short: tr("воркшоп"), many: tr("Воркшопи") },
  language: { title: tr("Лекторат"), short: tr("лекторат"), many: tr("Лекторати") },
  other: { title: tr("Інше"), short: tr("заняття"), many: tr("Інші") },
};
const OWN = { title: tr("Власна подія"), short: tr("подія"), many: tr("Власні події") };

/** Назва типу заняття: польська або мовою інтерфейсу, як вибрано в Налаштуваннях. */
export const kindName = (kind: Kind) =>
  kind === "own" ? OWN : (settings.kinds === "polish" ? POLISH : TRANSLATED)[kind];

export const SUBJECT_KINDS: Kind[] = ["lecture", "lab", "exercise", "workshop", "language", "other"];
export const EVENT_KINDS: Kind[] = [...SUBJECT_KINDS, "own"];

/** Лекція й лабораторна одного курсу мають однакову назву, тож додаємо тип. */
export const subjectLabel = (name: string | null, kind: Kind | null) =>
  name ? (kind ? `${name} · ${kindName(kind).short}` : name) : tr("Без предмета");

export const lessonsCount = (n: number) => plural(n, "заняття", "заняття", "занять");
export const eventsCount = (n: number) => plural(n, "подія", "події", "подій");
export const subjectsCount = (n: number) => plural(n, "предмет", "предмети", "предметів");

export const place = (e: Pick<CalendarEvent, "online" | "room">) =>
  e.online ? tr("онлайн") : e.room ? tr("с. {0}", e.room) : "";

export const kindAndPlace = (e: CalendarEvent) =>
  [kindName(e.kind).short, place(e)].filter(Boolean).join(" · ");

/** «Sztuczna inteligencja gr.1» → «SI gr.1», щоб мітка вмістилася в подію. */
export function shortGroup(label: string): string {
  const [, name, group] = /^(.*?)(\s+gr\.\d+)?$/.exec(label)!;
  const initials = name
    .split(/\s+/)
    .filter((w) => w.length > 1)
    .map((w) => w[0].toUpperCase())
    .join("");
  return `${initials}${group ?? ""}`;
}

export function summaryText(s: ImportSummary): string {
  const parts = [
    s.added && tr("додано {0}", s.added),
    s.updated && tr("оновлено {0}", s.updated),
    s.removed && tr("видалено {0}", s.removed),
    s.unchanged && tr("без змін {0}", s.unchanged),
    s.kept && tr("залишено зміненими вручну {0}", s.kept),
  ].filter(Boolean);
  return parts.length ? parts.join(" · ") : tr("занять не знайдено");
}

/** Що записала синхронізація; порожньо, якщо нічого. */
export function syncText(r: SyncReport): string {
  return [
    r.topics && plural(r.topics, "нова тема", "нові теми", "нових тем"),
    r.tasks && plural(r.tasks, "нове завдання", "нові завдання", "нових завдань"),
    r.files && plural(r.files, "новий файл", "нові файли", "нових файлів"),
    r.due && plural(r.due, "термін", "терміни", "термінів"),
    r.done && tr("виконано {0}", tasksCount(r.done)),
    r.grades && plural(r.grades, "оцінка", "оцінки", "оцінок"),
    r.schedule && tr("розклад: {0}", summaryText({ ...r.schedule, unchanged: 0, kept: 0 })),
    r.failed.length > 0 && tr("не завантажено: {0}", r.failed.join(", ")),
  ]
    .filter(Boolean)
    .join(" · ");
}

export const STATUSES: Record<Status, string> = {
  todo: tr("Не розпочато"),
  doing: tr("В роботі"),
  done: tr("Виконано"),
};
export const PRIORITIES = [tr("Низький"), tr("Звичайний"), tr("Високий")];

export const tasksCount = (n: number) => plural(n, "завдання", "завдання", "завдань");
export const filesCount = (n: number) => plural(n, "файл", "файли", "файлів");

/** Скільки лишилося до терміну. `urgent`: два дні або менше. */
export function due(task: Task): { text: string; tone: "late" | "urgent" | "calm" | "done" } | null {
  if (task.status === "done") {
    return { text: task.completed_on ? tr("виконано {0}", short(task.completed_on)) : tr("виконано"), tone: "done" };
  }
  if (!task.due_date) return null;
  const days = daysBetween(today(), task.due_date);
  if (days < 0) return { text: tr("прострочено · {0}", short(task.due_date)), tone: "late" };
  const time = task.due_time ? `, ${task.due_time}` : "";
  const text =
    days === 0
      ? tr("сьогодні{0}", time)
      : days === 1
        ? tr("завтра{0}", time)
        : days <= 14
          ? plural(days, "день", "дні", "днів")
          : tr("до {0}", short(task.due_date));
  return { text, tone: days <= 2 ? "urgent" : "calm" };
}

const decimal = new Intl.NumberFormat(LOCALE, { maximumFractionDigits: 2 });
/** 4.333 → «4,33» */
export const mark = (value: number) => decimal.format(value);
export const gradeValue = (g: Pick<Grade, "unit" | "value">) =>
  g.unit === "pass" ? PASS[g.value] : g.unit === "percent" ? `${mark(g.value)} %` : mark(g.value);
/** Оцінки без числа. Польською, бо саме так їх називає викладач. */
export const PASS = ["Negatywna", "Pozytywna"];

/** Оцінки, які може поставити викладач, і мітки меж у Налаштуваннях. */
export const MARKS = [3, 3.5, 4, 4.5, 5];

/** Середній бал семестру: кожен предмет з оцінками важить однаково. */
export function semesterAverage(subjects: { average: number | null }[]): number | null {
  const known = subjects.flatMap((s) => s.average ?? []);
  return known.length ? known.reduce((sum, x) => sum + x, 0) / known.length : null;
}

/** За скільки годин нагадати. */
export const REMIND_HOURS = [1, 3, 6, 12, 24, 48, 72, 168];
export const remindLabel = (hours: number) =>
  hours === 0
    ? tr("Не нагадувати")
    : hours % 24
      ? tr("За {0}", plural(hours, "годину", "години", "годин"))
      : tr("За {0}", plural(hours / 24, "день", "дні", "днів"));

/** 3000 → «50 хв», 6000 → «1 год 40 хв» */
export function duration(seconds: number): string {
  const minutes = Math.round(seconds / 60);
  const parts = [minutes >= 60 && tr("{0} год", Math.floor(minutes / 60)), minutes % 60 && tr("{0} хв", minutes % 60)];
  return parts.filter(Boolean).join(" ") || tr("0 хв");
}
/** Коротко, для підпису над стовпчиком: «50 хв», «4,2 год». */
export const hours = (seconds: number) =>
  seconds < 3600 ? duration(seconds) : tr("{0} год", number.format(seconds / 3600));

/** «PDF», «ZIP», «URL» для мітки біля файлу. */
export function fileType(file: Pick<Attachment, "name" | "url">): string {
  if (file.url) return "URL";
  const dot = file.name.lastIndexOf(".");
  return dot > 0 ? file.name.slice(dot + 1, dot + 6).toUpperCase() : tr("ФАЙЛ");
}

/** «Лаб 4.pdf» → «Лаб 4» */
export const withoutExtension = (name: string) => name.replace(/(?<=.)\.[^.\s]{1,5}$/, "");

const number = new Intl.NumberFormat(LOCALE, { maximumFractionDigits: 1 });
export function fileSize(bytes: number): string {
  if (bytes < 1024) return tr("{0} Б", bytes);
  if (bytes < 1024 ** 2) return tr("{0} КБ", number.format(bytes / 1024));
  if (bytes < 1024 ** 3) return tr("{0} МБ", number.format(bytes / 1024 ** 2));
  return tr("{0} ГБ", number.format(bytes / 1024 ** 3));
}

export const fileNote = (file: Pick<Attachment, "url" | "size" | "missing">) =>
  file.missing ? tr("немає на диску") : file.url ? tr("посилання") : fileSize(file.size);
