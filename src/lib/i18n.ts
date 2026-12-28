/**
 * Мова інтерфейсу. Ключ перекладу — сам український текст, тож код читається без словника:
 * `tr("Пройдено {0} з {1}", done, total)`. Переклади лежать у `src/locales`, а `npm run check:text`
 * стежить, щоб жоден рядок не лишився без них.
 *
 * Мову читаємо один раз під час запуску: після її зміни сторінка завантажується наново.
 */
import en from "../locales/en.json";
import pl from "../locales/pl.json";
import { type Language, settings } from "./settings";

interface Dictionary {
  /** Тексти інтерфейсу. */
  interface: Record<string, string>;
  /** Форми множини через «|»: для англійської дві, для польської три. */
  plurals: Record<string, string>;
  /** Повідомлення з Rust: він завжди пише українською. */
  messages: Record<string, string>;
}

const DICTIONARIES: Record<Language, Dictionary | null> = { uk: null, en, pl };
const dictionary = DICTIONARIES[settings.language];

/** Для дат, чисел і множини. */
export const LOCALE = { uk: "uk-UA", en: "en-GB", pl: "pl-PL" }[settings.language];

export const LANGUAGES: [Language, string][] = [
  ["uk", "Українська"],
  ["en", "English"],
  ["pl", "Polski"],
];

const fill = (text: string, values: unknown[]) =>
  text.replace(/\{(\d)\}/g, (_, i) => {
    const value = values[Number(i)];
    return value === null || value === undefined || value === false ? "" : String(value);
  });

/** Текст мовою інтерфейсу; `{0}`, `{1}` замінюються значеннями. */
export const tr = (text: string, ...values: unknown[]): string => fill(dictionary?.interface[text] ?? text, values);

const rules = new Intl.PluralRules(LOCALE);

/** plural(5, "заняття", "заняття", "занять") → «5 занять» */
export function plural(n: number, one: string, few: string, many: string): string {
  const forms = dictionary?.plurals[`${one}|${few}|${many}`]?.split("|") ?? [one, few, many];
  const index = { one: 0, few: 1 }[rules.select(n) as "one" | "few"] ?? forms.length - 1;
  return `${n} ${forms[index]}`;
}

const escape = (text: string) => text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
/** Шаблони повідомлень як вирази; найдовші перші, бо вони точніші. */
const patterns = Object.entries(dictionary?.messages ?? {})
  .filter(([text]) => text.includes("{"))
  .sort(([a], [b]) => b.length - a.length)
  .map(([text, translation]) => ({
    pattern: new RegExp(`^${text.split(/\{\d\}/).map(escape).join("([\\s\\S]*?)")}$`),
    // Номери значень у тому порядку, у якому вони стоять в українському тексті.
    order: [...text.matchAll(/\{(\d)\}/g)].map((m) => Number(m[1])),
    translation,
  }));

/** Перекладає готове повідомлення з Rust разом із вкладеними в нього. Незнайоме лишає як є. */
export function translate(message: string): string {
  if (!dictionary) return message;
  const exact = dictionary.messages[message];
  if (exact) return exact;
  for (const { pattern, order, translation } of patterns) {
    const found = pattern.exec(message);
    if (!found) continue;
    const values: string[] = [];
    order.forEach((n, i) => (values[n] = translate(found[i + 1])));
    return fill(translation, values);
  }
  return message;
}
