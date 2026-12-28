/** Дати всюди зберігаються як рядки «РРРР-ММ-ДД» у місцевому часі. */
import type { Semester } from "./api";
import { settings } from "./settings";
import { LOCALE, tr } from "./i18n";

export const iso = (d: Date) =>
  [d.getFullYear(), d.getMonth() + 1, d.getDate()].map((n) => String(n).padStart(2, "0")).join("-");

export function parse(date: string): Date {
  const [y, m, d] = date.split("-").map(Number);
  return new Date(y, m - 1, d);
}

export const today = () => iso(new Date());

export function addDays(date: string, days: number): string {
  const d = parse(date);
  d.setDate(d.getDate() + days);
  return iso(d);
}

export function addMonths(date: string, months: number): string {
  const d = parse(date);
  return iso(new Date(d.getFullYear(), d.getMonth() + months, 1));
}

/** Дата, як її друкують: 05.01.2027, 5.1.27, 5/1, 0501. Без року — найближча до сьогодні. */
export function readDate(text: string): string | null {
  const typed = text.trim();
  const year = /^(\d{4})-(\d{1,2})-(\d{1,2})$/.exec(typed);
  if (year) return exact(Number(year[1]), Number(year[2]), Number(year[3]));
  const found =
    /^(\d{1,2})[.,/\- ]+(\d{1,2})(?:[.,/\- ]+(\d{4}|\d{2}))?[.,/\- ]*$/.exec(typed) ??
    /^(\d{2})(\d{2})(\d{4}|\d{2})?$/.exec(typed);
  if (!found) return null;
  const [day, month] = [Number(found[1]), Number(found[2])];
  if (found[3]) return exact(Number(found[3]) + (found[3].length === 2 ? 2000 : 0), month, day);
  const now = today();
  const distance = (date: string) => Math.abs(daysBetween(now, date));
  const near = [-1, 0, 1].flatMap((n) => exact(Number(now.slice(0, 4)) + n, month, day) ?? []);
  return near.sort((a, b) => distance(a) - distance(b))[0] ?? null;
}

/** `null` для дат, яких не буває: 31.02. */
function exact(year: number, month: number, day: number): string | null {
  const date = iso(new Date(year, month - 1, day));
  const wanted = [String(year), ...[month, day].map((n) => String(n).padStart(2, "0"))].join("-");
  return date === wanted && year >= 1900 ? date : null;
}

/** Перший день того самого тижня: понеділок або неділя, як у Налаштуваннях. */
export const weekStart = (date: string) =>
  addDays(date, -((parse(date).getDay() - settings.firstDay + 7) % 7));

export const isWeekend = (date: string) => [0, 6].includes(parse(date).getDay());

export const daysBetween = (from: string, to: string) =>
  Math.round((parse(to).getTime() - parse(from).getTime()) / 86_400_000);

/** Шість тижнів, які показує сітка місяця (зайвий останній відкидаємо). */
export function monthWeeks(date: string): string[][] {
  const first = `${date.slice(0, 7)}-01`;
  const start = weekStart(first);
  const weeks = Array.from({ length: 6 }, (_, w) =>
    Array.from({ length: 7 }, (_, d) => addDays(start, w * 7 + d)),
  );
  return weeks.filter((week) => week.some((d) => d.slice(0, 7) === date.slice(0, 7)));
}

export function semesterWeek(semester: Semester, date: string) {
  const start = weekStart(semester.start_date);
  const total = Math.floor(daysBetween(start, semester.end_date) / 7) + 1;
  const current = Math.floor(daysBetween(start, date) / 7) + 1;
  return { total, current: Math.min(Math.max(current, 0), total) };
}

/** Сьогодні або найближчий день усередині семестру. */
export function clampToSemester(semester: Semester, date: string): string {
  if (date < semester.start_date) return semester.start_date;
  return date > semester.end_date ? semester.end_date : date;
}

const format = (options: Intl.DateTimeFormatOptions) => {
  const f = new Intl.DateTimeFormat(LOCALE, options);
  return (date: string) => f.format(parse(date));
};
const upperFirst = (s: string) => s[0].toUpperCase() + s.slice(1);

export const dayMonth = format({ day: "numeric", month: "long" });
export const short = format({ day: "2-digit", month: "2-digit" });
export const full = format({ day: "2-digit", month: "2-digit", year: "numeric" });
/** Підказка в порожньому полі дати. */
export const DATE_HINT = tr("дд.мм.рррр");
const monthShort = format({ month: "short" });
/** «Гру» */
export const monthName = (date: string) => upperFirst(monthShort(date)).replace(".", "").slice(0, 4);
const weekdayLong = format({ weekday: "long" });
const weekdayShort = format({ weekday: "short" });
export const weekday = (date: string) => upperFirst(weekdayLong(date));
export const weekdayName = (date: string) => upperFirst(weekdayShort(date));

const MONTHS = tr("Січень Лютий Березень Квітень Травень Червень Липень Серпень Вересень Жовтень Листопад Грудень").split(" ");
export const monthTitle = (date: string) =>
  `${MONTHS[parse(date).getMonth()]} ${date.slice(0, 4)}`;

export function weekTitle(start: string): string {
  const end = addDays(start, 6);
  const from = start.slice(0, 7) === end.slice(0, 7) ? String(parse(start).getDate()) : dayMonth(start);
  return `${from} – ${dayMonth(end)} ${end.slice(0, 4)}`;
}

export const clock = (d: Date) =>
  [d.getHours(), d.getMinutes()].map((n) => String(n).padStart(2, "0")).join(":");

export const minutes = (time: string) => {
  const [h, m] = time.split(":").map(Number);
  return h * 60 + m;
};

const relative = new Intl.RelativeTimeFormat(LOCALE, { numeric: "auto" });

/** «5 хвилин тому», «вчора»; давніше за тиждень — дата. */
export function ago(seconds: number): string {
  const passed = Math.max(0, Date.now() / 1000 - seconds);
  if (passed < 60) return tr("щойно");
  if (passed < 3600) return relative.format(-Math.floor(passed / 60), "minute");
  const date = iso(new Date(seconds * 1000));
  const days = daysBetween(date, today());
  if (days === 0) return relative.format(-Math.floor(passed / 3600), "hour");
  return days <= 7 ? relative.format(-days, "day") : full(date);
}
