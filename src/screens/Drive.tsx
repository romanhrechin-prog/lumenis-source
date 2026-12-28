/** Синхронізація між комп'ютерами через Google Drive користувача. */
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { type ReactNode, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api, type DataContents, type DriveChoice, type DriveConflict, type DriveStatus } from "../lib/api";
import { ago, dayMonth, iso } from "../lib/dates";
import { plural, tr } from "../lib/i18n";
import { rereadPages, savePages } from "../lib/page";
import { useApp } from "../lib/state";
import { Dialog } from "../ui";
import { Row } from "./Settings";

/** Відправляти після такої тиші, щоб не робити цього після кожної літери. */
const QUIET = 15_000;
/** Як часто дивитися, чи є щось нове з іншого комп'ютера. */
const PAUSE = 5 * 60_000;
/** Скільки ще працювати після закриття вікна. */
const FAREWELL = 15_000;

type Stage =
  | { kind: "idle" | "signing" | "syncing" | "offline" }
  | { kind: "moving"; sending: boolean; percent: number }
  | { kind: "failed"; error: string };

export interface DriveSync {
  status: DriveStatus | null;
  stage: Stage;
  conflict: DriveConflict | null;
  connect: () => Promise<void>;
  disconnect: () => Promise<void>;
  sync: () => Promise<void>;
  choose: () => void;
  dialog: ReactNode;
}

let running: Promise<void> = Promise.resolve();
/** Закінчується разом із синхронізацією, яка зараз триває. */
export const driveIdle = () => running;

/** `revision` збільшується після кожної зміни даних. */
export function useDrive(revision: number, refresh: () => Promise<void>, notify: (message: string) => void): DriveSync {
  const [status, setStatus] = useState<DriveStatus | null>(null);
  const [stage, setStage] = useState<Stage>({ kind: "idle" });
  const [conflict, setConflict] = useState<DriveConflict | null>(null);
  const [choosing, setChoosing] = useState(false);
  const last = useRef({ at: 0, error: "", shown: "" });
  const active = !!status?.email && !status.signed_out;

  const readStatus = useCallback(async () => setStatus(await api.driveStatus()), []);
  useEffect(() => {
    readStatus().catch((e) => notify(String(e)));
  }, [readStatus, notify]);

  /** Помилку віддає тому, хто викликав. */
  const run = useCallback(
    (choice: DriveChoice | null, thorough: boolean) => {
      const work = async () => {
        await running.catch(() => {});
        await savePages();
        setStage({ kind: "syncing" });
        last.current.at = Date.now();
        try {
          const report = await api.syncDrive(choice, thorough);
          setStage({ kind: report.kind === "offline" ? "offline" : "idle" });
          if (report.kind === "done") {
            setConflict(null);
            last.current.error = "";
            if (report.received) {
              await refresh();
              await rereadPages();
            }
            if (report.copy) notify(tr("Другу версію збережено: {0}", report.copy));
          } else if (report.kind === "conflict") {
            setConflict(report.conflict);
            // Саме вікно з'являється раз для кожної версії, далі є кнопка в Налаштуваннях.
            if (last.current.shown !== report.conflict.version && !document.querySelector("dialog[open]")) {
              last.current.shown = report.conflict.version;
              setChoosing(true);
            }
          }
        } catch (e) {
          setStage({ kind: "failed", error: String(e) });
          throw e;
        } finally {
          await readStatus().catch(() => {});
        }
      };
      const result = work();
      running = result.catch(() => {});
      return result;
    },
    [refresh, notify, readStatus],
  );

  const attempt = useCallback(() => {
    // Відкрите вікно може саме показувати ці дані.
    if (document.querySelector("dialog[open]")) return;
    run(null, false).catch((e) => {
      // Та сама помилка раз у раз лише заважала б; у Налаштуваннях її видно завжди.
      if (last.current.error !== String(e)) notify(tr("Синхронізація: {0}", e));
      last.current.error = String(e);
    });
  }, [run, notify]);

  useEffect(() => {
    if (!active) return;
    attempt();
    const overdue = (pause: number) => () => Date.now() - last.current.at > pause && attempt();
    // Щохвилини, бо під час сну комп'ютера довгий таймер стоїть.
    const timer = window.setInterval(overdue(PAUSE), 60_000);
    const focused = overdue(60_000);
    window.addEventListener("focus", focused);
    return () => {
      clearInterval(timer);
      window.removeEventListener("focus", focused);
    };
  }, [active, attempt]);

  useEffect(() => {
    if (!active) return;
    const timer = window.setTimeout(attempt, QUIET);
    return () => clearTimeout(timer);
  }, [active, revision, attempt]);

  // Перед закриттям дописуємо сторінки й відправляємо останні зміни: вікно ховається одразу,
  // а програма закінчує роботу без нього.
  useEffect(() => {
    const appWindow = getCurrentWindow();
    const listening = appWindow.onCloseRequested(async (event) => {
      await savePages();
      if (!active) return;
      await appWindow.hide();
      const limit = new Promise((done) => setTimeout(done, FAREWELL));
      await Promise.race([run(null, false).catch(() => {}), limit]);
      // Lumenis тим часом відкрили знову.
      if (await appWindow.isVisible()) event.preventDefault();
    });
    return () => void listening.then((stop) => stop());
  }, [active, run]);

  useEffect(() => {
    const listening = listen<{ sending: boolean; done: number; total: number }>("drive-progress", ({ payload }) => {
      const { sending, done, total } = payload;
      setStage({ kind: "moving", sending, percent: total ? Math.floor((done / total) * 100) : 100 });
    });
    return () => void listening.then((stop) => stop());
  }, []);

  const connect = useCallback(async () => {
    setStage({ kind: "signing" });
    try {
      await api.connectDrive();
      setStage({ kind: "idle" });
      // Далі синхронізація починається сама: `active` стає true.
      await readStatus();
    } catch (e) {
      setStage({ kind: "idle" });
      notify(String(e));
    }
  }, [readStatus, notify]);

  const disconnect = useCallback(async () => {
    try {
      await api.disconnectDrive();
      setConflict(null);
      setStage({ kind: "idle" });
      last.current = { at: 0, error: "", shown: "" };
    } catch (e) {
      notify(String(e));
    }
    await readStatus();
  }, [readStatus, notify]);

  const sync = useCallback(() => run(null, true).catch((e) => notify(String(e))), [run, notify]);
  const choose = useCallback(() => setChoosing(true), []);
  const dialog = choosing && conflict && (
    <ChoiceDialog
      conflict={conflict}
      onChoose={(side) => run({ side, version: conflict.version }, false)}
      onClose={() => setChoosing(false)}
    />
  );
  return useMemo(
    () => ({ status, stage, conflict, connect, disconnect, sync, choose, dialog }),
    // dialog створюється щоразу наново, але залежить лише від цього.
    [status, stage, conflict, connect, disconnect, sync, choose, choosing],
  );
}

function stateText({ status, stage, conflict }: DriveSync): string {
  if (stage.kind === "signing") return tr("Чекаю на вхід у браузері…");
  if (status?.signed_out) return tr("Google просить увійти знову");
  if (stage.kind === "moving") {
    return stage.sending ? tr("Відправляю файли, {0} %", stage.percent) : tr("Отримую файли, {0} %", stage.percent);
  }
  if (stage.kind === "syncing") return tr("Синхронізую…");
  if (conflict) return tr("Дані змінено на двох комп'ютерах. Вибери, які залишити");
  if (stage.kind === "failed") return stage.error;
  const synced = status?.synced ? tr("синхронізовано {0}", ago(status.synced)) : tr("ще не синхронізовано");
  return stage.kind === "offline" ? tr("Немає зв'язку з Google Drive · {0}", synced) : `Google Drive · ${synced}`;
}

export function DriveSettings() {
  const { drive } = useApp();
  const { status, stage } = drive;
  if (!status?.available) return null;
  const signing = stage.kind === "signing";
  const busy = stage.kind === "syncing" || stage.kind === "moving";
  return (
    <section>
      <h2>{tr("Синхронізація між комп'ютерами")}</h2>
      <ul className="rows">
        <Row
          title={status.email ?? "Google Drive"}
          text={
            status.email || signing
              ? stateText(drive)
              : tr("Ті самі дані на всіх твоїх комп'ютерах. Lumenis зберігає їх у своїй папці на твоєму Google Drive, а решти файлів там не бачить")
          }
        >
          {signing ? (
            <button className="button" onClick={() => api.cancelDrive()}>
              {tr("Скасувати")}
            </button>
          ) : (
            <>
              {status.email && (
                <button className="button" disabled={busy} onClick={drive.disconnect}>
                  {tr("Вийти")}
                </button>
              )}
              {!status.email || status.signed_out ? (
                <button className="button primary" onClick={drive.connect}>
                  {status.email ? tr("Увійти знову") : tr("Увійти через Google")}
                </button>
              ) : drive.conflict ? (
                <button className="button primary" disabled={busy} onClick={drive.choose}>
                  {tr("Вибрати")}
                </button>
              ) : (
                <button className="button primary" disabled={busy} onClick={drive.sync}>
                  {tr("Синхронізувати")}
                </button>
              )}
            </>
          )}
        </Row>
      </ul>
    </section>
  );
}

/** Кнопка на першому екрані, де ще немає жодного семестру. */
export function DriveStart({ drive }: { drive: DriveSync }) {
  const { status, stage } = drive;
  if (!status?.available) return null;
  if (stage.kind === "signing") {
    return (
      <>
        <button className="button" onClick={() => api.cancelDrive()}>
          {tr("Скасувати")}
        </button>
        <p className="muted small">{stateText(drive)}</p>
      </>
    );
  }
  if (status.email && !status.signed_out) {
    const waiting = stage.kind === "idle" && status.synced;
    return <p className="muted small">{waiting ? tr("На Google Drive ще немає даних Lumenis") : stateText(drive)}</p>;
  }
  return (
    <button className="button" onClick={drive.connect}>
      {tr("Узяти дані з Google Drive")}
    </button>
  );
}

function contents(data: DataContents): string {
  return [
    plural(data.subjects, "предмет", "предмети", "предметів"),
    plural(data.topics, "тема", "теми", "тем"),
    plural(data.tasks, "завдання", "завдання", "завдань"),
    plural(data.notes, "нотатка", "нотатки", "нотаток"),
  ].join(" · ");
}

function ChoiceDialog(props: {
  conflict: DriveConflict;
  onChoose: (side: DriveChoice["side"]) => Promise<void>;
  onClose: () => void;
}) {
  const { conflict } = props;
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const choose = async (side: DriveChoice["side"]) => {
    setBusy(true);
    setError("");
    try {
      await props.onChoose(side);
      props.onClose();
    } catch (e) {
      setError(String(e));
      setBusy(false);
    }
  };
  const at = new Date(conflict.saved_at * 1000);
  const time = `${String(at.getHours()).padStart(2, "0")}:${String(at.getMinutes()).padStart(2, "0")}`;
  const versions: [DriveChoice["side"], string, string, DataContents][] = [
    ["here", tr("Цей комп'ютер"), tr("Дані, які зараз відкрито"), conflict.here],
    ["drive", "Google Drive", tr("З комп'ютера {0}, {1}, {2}", conflict.device, dayMonth(iso(at)), time), conflict.drive],
  ];
  return (
    <Dialog
      title={tr("Які дані залишити?")}
      subtitle={
        conflict.first
          ? tr("Тут і на Google Drive лежать різні дані")
          : tr("Дані змінено і тут, і на іншому комп'ютері")
      }
      onClose={() => !busy && props.onClose()}
    >
      {versions.map(([side, title, about, data]) => (
        <div key={side} className="notice version-choice">
          <div className="grow">
            <div>{title}</div>
            <div className="muted small">{about}</div>
            <div className="muted small">{data.semesters.join(", ") || tr("Семестрів немає")}</div>
            <div className="muted small">{contents(data)}</div>
          </div>
          <button className="button" disabled={busy} onClick={() => choose(side)}>
            {tr("Залишити ці")}
          </button>
        </div>
      ))}
      <p className="secondary">
        {busy
          ? tr("Зберігаю другу версію й синхронізую…")
          : tr("Вибрані дані будуть на всіх комп'ютерах. Другу версію Lumenis збереже у файл .zip поруч із папкою даних: її можна відкрити через «Відновити з копії».")}
      </p>
      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
    </Dialog>
  );
}
