import { createContext, useContext, useEffect, useState } from "react";
import {
  api,
  type ActiveDay,
  type AppInfo,
  type CalendarEvent,
  type Grade,
  type LinkTarget,
  type Note,
  type FileRef,
  type Reminder,
  type Semester,
  type Session,
  type Study,
  type Subject,
  type SubjectFile,
  type Task,
  type Topic,
  type TopicFile,
} from "./api";
import type { Settings, SettingsTab } from "./settings";
import type { TimerState } from "./timer";
import type { DriveSync } from "../screens/Drive";
import type { Updates } from "../screens/Update";

export type Screen = "home" | "subjects" | "calendar" | "notes" | "focus" | "settings";
export type SubjectTab = "overview" | "topics" | "notes" | "grades";

/** Де зараз користувач і що там відкрито. */
export interface Route {
  screen: Screen;
  subject?: number;
  tab?: SubjectTab;
  topic?: number;
  /** Завдання, вікно якого відкрити на сторінці предмета. */
  task?: number;
  /** Нотатка на екрані «Нотатки» або у вкладці предмета. */
  note?: number;
  /** День і подія в календарі. */
  date?: string;
  event?: number;
  /** Вкладка Налаштувань; без неї — відкрита останньою. */
  section?: SettingsTab;
}

export interface AppState {
  info: AppInfo;
  semester: Semester;
  semesters: Semester[];
  subjects: Subject[];
  /** Усі завдання семестру, невиконані з найближчим терміном перші. */
  tasks: Task[];
  /** Усі оцінки семестру, найновіші перші. */
  grades: Grade[];
  study: Study;
  /** Вміст дзвіника. */
  reminders: Reminder[];
  /** Чи приходять сповіщення, коли вікно закрите. */
  background: boolean;
  /** Таймер фокусу або перерви, `null` — не запущено. */
  timer: TimerState | null;
  /** Збільшується після кожної зміни даних, щоб екрани перечитали їх. */
  revision: number;
  refresh: () => Promise<void>;
  /** Відкриває екран. `replace` — замість нинішнього, щоб «назад» до нього не повертало. */
  go: (to: Screen | Route, replace?: boolean) => void;
  /** Уточнює, що відкрито на нинішньому екрані, щоб «назад» повернуло саме туди. */
  remember: (route: Route) => void;
  /** Те саме, але спершу перемикає семестр, якщо потрібно інший. */
  visit: (semester: number, to: Route) => Promise<void>;
  openSearch: () => void;
  updates: Updates;
  drive: DriveSync;
  changeSettings: (change: Partial<Settings>) => void;
  notify: (message: string) => void;
  /** PDF, документи, презентації й зображення показує в Lumenis, решту відкриває в іншій програмі, посилання — у браузері. */
  openFile: (file: FileRef, about: { name: string; url?: string | null; missing?: boolean }, place: string) => void;
}

export const AppContext = createContext<AppState | null>(null);

export function useApp(): AppState {
  const app = useContext(AppContext);
  if (!app) throw new Error("useApp поза AppContext");
  return app;
}

/** Дані, які перечитуються після кожної зміни. `null` — ще завантажуються. */
function useData<T>(load: () => Promise<T>, key: string): T | null {
  const { revision, notify } = useApp();
  const [data, setData] = useState<{ key: string; value: T } | null>(null);
  useEffect(() => {
    let current = true;
    load()
      .then((value) => current && setData({ key, value }))
      .catch((e) => notify(String(e)));
    return () => {
      current = false;
    };
    // load залежить лише від key
  }, [key, revision, notify]);
  return data?.key === key ? data.value : null;
}

/** Події активного семестру за проміжок дат включно. */
export function useEvents(from: string, to: string): CalendarEvent[] {
  const { semester } = useApp();
  return useData(() => api.events(semester.id, from, to), `${semester.id} ${from} ${to}`) ?? NONE;
}

/** Сесії фокусу активного семестру, найновіші перші. */
export function useSessions(): Session[] {
  const { semester } = useApp();
  return useData(() => api.sessions(semester.id), `sessions ${semester.id}`) ?? NONE;
}

export const useTopics = (subject: number): Topic[] | null =>
  useData(() => api.topics(subject), `${subject}`);

export const useTopicFiles = (topic: number): TopicFile[] =>
  useData(() => api.topicFiles(topic), `${topic}`) ?? NONE;

export const useSubjectFiles = (subject: number): SubjectFile[] =>
  useData(() => api.subjectFiles(subject), `${subject}`) ?? NONE;

/** `null` — ще завантажуються. */
export const useNotes = (query = ""): Note[] | null => useData(() => api.notes(query), `notes ${query}`);

export const useLinkTargets = (): LinkTarget[] => useData(() => api.linkTargets(), "links") ?? NONE;

/** Дні, коли щось робилося, у всіх семестрах. */
export const useActivity = (from: string, to: string): ActiveDay[] =>
  useData(() => api.activity(from, to), `activity ${from} ${to}`) ?? NONE;

const NONE: never[] = [];

/** Поточний час, що оновлюється сам. */
export function useNow(): Date {
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    const timer = window.setInterval(() => setNow(new Date()), 20_000);
    return () => clearInterval(timer);
  }, []);
  return now;
}

/** Виконує дію, перечитує дані й показує помилку, якщо щось пішло не так. */
export function useAction() {
  const { refresh, notify } = useApp();
  return async (action: () => Promise<unknown>) => {
    try {
      await action();
    } catch (e) {
      notify(String(e));
    }
    await refresh();
  };
}
