import { open, save } from "@tauri-apps/plugin-dialog";
import { type ReactNode, useState } from "react";
import { api, type Backup } from "../lib/api";
import { full, today } from "../lib/dates";

import { savePages } from "../lib/page";
import { Dialog } from "../ui";
import { plural, tr } from "../lib/i18n";

const FILTERS = [{ name: tr("Резервна копія Lumenis"), extensions: ["zip"] }];

function contents(backup: Backup): string {
  return [
    plural(backup.subjects, "предмет", "предмети", "предметів"),
    plural(backup.topics, "тема", "теми", "тем"),
    plural(backup.tasks, "завдання", "завдання", "завдань"),
    plural(backup.notes, "нотатка", "нотатки", "нотаток"),
  ].join(" · ");
}

/** Зберігає всі дані в один файл. `saved` — куди саме щойно збережено. */
export function useExport(notify: (message: string) => void) {
  const [busy, setBusy] = useState(false);
  const [saved, setSaved] = useState("");
  const start = async () => {
    setBusy(true);
    try {
      const chosen = await save({
        title: tr("Куди зберегти резервну копію"),
        defaultPath: `Lumenis ${today()}.zip`,
        filters: FILTERS,
      });
      if (!chosen) return;
      setSaved("");
      await savePages();
      await api.exportData(chosen);
      setSaved(chosen);
    } catch (e) {
      notify(String(e));
    } finally {
      setBusy(false);
    }
  };
  return { busy, saved, start };
}

/** Вибір файлу копії та вікно з підтвердженням, яке треба показати на екрані. */
export function useRestore(notify: (message: string) => void): { choose: () => void; dialog: ReactNode } {
  const [chosen, setChosen] = useState<{ path: string; backup: Backup } | null>(null);
  const choose = async () => {
    try {
      const path = await open({ title: tr("Файл резервної копії"), filters: FILTERS });
      if (path) setChosen({ path, backup: await api.inspectBackup(path) });
    } catch (e) {
      notify(String(e));
    }
  };
  return { choose, dialog: chosen && <RestoreDialog {...chosen} onClose={() => setChosen(null)} /> };
}

function RestoreDialog({ path, backup, onClose }: { path: string; backup: Backup; onClose: () => void }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const restore = async () => {
    setBusy(true);
    setError("");
    try {
      await savePages();
      // Якщо все вдалося, застосунок перезапускається і сюди вже не повертається.
      await api.restoreData(path);
    } catch (e) {
      setError(String(e));
      setBusy(false);
    }
  };
  const [date, time] = backup.created?.split("T") ?? [];
  return (
    <Dialog
      title={tr("Відновити дані з копії?")}
      subtitle={date && tr("Копія від {0}, {1}", full(date), time.slice(0, 5))}
      onClose={() => !busy && onClose()}
      footer={
        <>
          <button className="button" disabled={busy} onClick={onClose}>
            {tr("Скасувати")}
          </button>
          <button className="button primary" disabled={busy} onClick={restore}>
            {busy ? tr("Відновлюю…") : tr("Відновити й перезапустити")}
          </button>
        </>
      }
    >
      <div className="notice">
        <div>{backup.semesters.join(", ") || tr("Семестрів немає")}</div>
        <div className="muted small">{contents(backup)}</div>
      </div>
      <p className="secondary">
        {tr("Lumenis відкриє дані з копії замість нинішніх. Нинішні не зникнуть: уся папка залишиться поруч під назвою «… до відновлення» з сьогоднішньою датою.")}
      </p>
      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
    </Dialog>
  );
}
