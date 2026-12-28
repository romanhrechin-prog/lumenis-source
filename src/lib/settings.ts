export type Theme = "dark" | "gray" | "light";
export type Language = "uk" | "en" | "pl";
export type SettingsTab = "general" | "study" | "reminders" | "sync" | "data" | "about";

/** Вигляд застосунку на цьому комп'ютері. Дані навчання сюди не потрапляють. */
export interface Settings {
  theme: Theme;
  language: Language;
  /** Як називати типи занять: польською, як в університеті, чи мовою інтерфейсу. */
  kinds: "polish" | "interface";
  /** 1 — понеділок, 0 — неділя. */
  firstDay: 0 | 1;
  /** Отримувати нові версії раніше за інших. */
  beta: boolean;
  /** Вкладка Налаштувань, відкрита останньою. */
  tab: SettingsTab;
}

const KEY = "settings";

const oneOf = <T>(value: unknown, known: readonly T[]): T => (known.includes(value as T) ? (value as T) : known[0]);

function load(): Settings {
  let saved: Partial<Settings> = {};
  try {
    saved = JSON.parse(localStorage.getItem(KEY) ?? "{}");
  } catch {
    // Пошкоджений запис — просто починаємо зі звичайних значень.
  }
  return {
    theme: oneOf(saved.theme, ["dark", "gray", "light"]),
    language: oneOf(saved.language, ["uk", "en", "pl"]),
    kinds: oneOf(saved.kinds, ["polish", "interface"]),
    firstDay: saved.firstDay === 0 ? 0 : 1,
    beta: saved.beta === true,
    tab: oneOf(saved.tab, ["general", "study", "reminders", "sync", "data", "about"]),
  };
}

/** Чинні налаштування. Екрани перемальовує `changeSettings` з `useApp`. */
export const settings = load();

export function applyTheme() {
  document.documentElement.dataset.theme = settings.theme;
  document.documentElement.lang = settings.language;
}

export function saveSettings(change: Partial<Settings>) {
  Object.assign(settings, change);
  localStorage.setItem(KEY, JSON.stringify(settings));
  applyTheme();
}
