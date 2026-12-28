import { useEffect, useRef, useState } from "react";
import { api, type PageSave } from "./api";
import { useApp } from "./state";
import { tr } from "./i18n";

const DELAY = 500;

export type PageStatus = "saved" | "saving" | "failed";

/** Звідки береться текст: сторінка теми або нотатка. */
export interface PageSource {
  key: string;
  load: () => Promise<string>;
  save: (text: string, base: string) => Promise<PageSave>;
}

export const topicSource = (id: number): PageSource => ({
  key: `topic ${id}`,
  load: () => api.page(id),
  save: (text, base) => api.savePage(id, text, base),
});

export const noteSource = (id: number): PageSource => ({
  key: `note ${id}`,
  load: () => api.noteText(id),
  save: (text, base) => api.saveNote(id, text, base),
});

/** Відкрита сторінка: зберігає зміни із затримкою, по черзі. */
class OpenPage {
  private timer = 0;
  private queue: Promise<void> = Promise.resolve();
  private pending: string | null = null;

  constructor(
    readonly source: PageSource,
    private base: string,
    private report: (status: PageStatus, message?: string) => void,
  ) {}

  change(text: string) {
    this.pending = text;
    this.report("saving");
    clearTimeout(this.timer);
    this.timer = window.setTimeout(() => this.save(), DELAY);
  }

  save(): Promise<void> {
    clearTimeout(this.timer);
    this.queue = this.queue.then(async () => {
      const text = this.pending;
      if (text === null) return;
      try {
        const result = await this.source.save(text, this.base);
        this.base = result.text;
        if (this.pending === text) this.pending = null;
        this.report(
          this.pending === null ? "saved" : "saving",
          result.replaced
            ? tr("Цей файл тим часом змінила інша програма. Її версія лежить у папці «Видалене».")
            : undefined,
        );
      } catch (e) {
        this.report("failed", String(e));
      }
    });
    return this.queue;
  }

  /** Новий текст, якщо файл змінили поза застосунком, поки тут нічого не редагували. */
  async reread(): Promise<string | null> {
    await this.save();
    const text = await this.source.load();
    if (this.pending !== null || text === this.base) return null;
    this.base = text;
    return text;
  }
}

const open = new Set<OpenPage>();

/** Дописує все незбережене. */
export async function savePages() {
  await Promise.all([...open].map((page) => page.save()));
}

const rereads = new Set<() => Promise<void>>();

/** Показує нові тексти відкритих сторінок, якщо файли замінила синхронізація. */
export async function rereadPages() {
  await Promise.all([...rereads].map((reread) => reread()));
}

/** `version` змінюється, коли текст треба показати заново. */
export function usePage(source: PageSource) {
  const { notify, refresh } = useApp();
  const [content, setContent] = useState<{ text: string; version: number } | null>(null);
  const [status, setStatus] = useState<PageStatus>("saved");
  const page = useRef<OpenPage>(null);

  useEffect(() => {
    let current = true;
    const show = (text: string) => setContent((c) => ({ text, version: (c?.version ?? 0) + 1 }));
    const reread = async () => {
      await page.current
        ?.reread()
        .then((text) => current && text !== null && show(text))
        .catch((e) => notify(String(e)));
    };
    source
      .load()
      .then((text) => {
        if (!current) return;
        page.current = new OpenPage(source, text, (next, message) => {
          if (current) setStatus(next);
          if (message) notify(message);
          // Списки поруч показують уривок і час зміни.
          if (next === "saved") refresh();
        });
        open.add(page.current);
        show(text);
      })
      .catch((e) => notify(String(e)));
    window.addEventListener("focus", reread);
    rereads.add(reread);
    return () => {
      current = false;
      window.removeEventListener("focus", reread);
      rereads.delete(reread);
      const closing = page.current;
      page.current = null;
      closing?.save().then(() => open.delete(closing));
    };
    // source залежить лише від key
  }, [source.key, notify, refresh]);

  return { content, status, change: (text: string) => page.current?.change(text) };
}
