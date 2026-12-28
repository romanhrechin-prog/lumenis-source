import list from "../../crates/core/src/sections.json";
import { type Language, settings } from "../lib/settings";

/** Блоки із живими даними з бази, які застосунок показує під деякими розділами. */
export type Block = "materials" | "tasks" | "work";
export type BlockHosts = Record<Block, HTMLElement>;

/** Відомий розділ сторінки теми. Той самий список читає `crates/core/src/page.rs`. */
export interface Section extends Record<Language, string> {
  id: string;
  /** Є в початковому шаблоні. */
  standard: boolean;
  /** Під заголовком стоїть блок застосунку. */
  block?: boolean;
  /** Є на кожній сторінці теми, прибрати його не можна. */
  required?: boolean;
}

export const SECTIONS: Section[] = list;

/** Розділ за заголовком будь-якою з мов: сторінку могли створити до зміни мови. */
export const findSection = (title: string) => SECTIONS.find((s) => [s.uk, s.en, s.pl].includes(title));

/** Назва відомого розділу мовою інтерфейсу; власний розділ лишається як є. */
export const sectionTitle = (title: string) => findSection(title)?.[settings.language] ?? title;

const heading = (line: string) => (line.startsWith("## ") ? line.slice(3).trim() : null);

/** Текст розділу без порожніх рядків по краях. */
export function sectionText(page: string, id: string): string {
  const { before: _, sections } = splitSections(page);
  return sections.find((s) => findSection(s.title)?.id === id)?.text.trim() ?? "";
}

/** Ділить сторінку на розділи `## …`. Рядки всередині блоків коду заголовками не вважаються. */
export function splitSections(page: string): { before: string; sections: { title: string; text: string }[] } {
  const parts: { title: string; lines: string[] }[] = [{ title: "", lines: [] }];
  let code = false;
  for (const line of page.split("\n")) {
    if (line.trimStart().startsWith("```")) code = !code;
    const title = code ? null : heading(line);
    if (title === null) parts[parts.length - 1].lines.push(line);
    else parts.push({ title, lines: [] });
  }
  const [before, ...sections] = parts.map(({ title, lines }) => ({ title, text: lines.join("\n") }));
  return { before: before.text, sections };
}
