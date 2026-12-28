import { listen } from "@tauri-apps/api/event";
import { Download } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { api, type AppInfo, type Update } from "../lib/api";
import { savePages } from "../lib/page";
import { settings } from "../lib/settings";
import { useApp } from "../lib/state";
import { Dialog, Segmented } from "../ui";
import { Row } from "./Settings";
import { tr } from "../lib/i18n";

const HOURS = 6;
const LAST = "last-version";

export interface Updates {
  /** Нова версія, яку можна встановити. */
  update: Update | null;
  /** Перевіряє зараз. Помилку віддає тому, хто викликав. */
  check: () => Promise<Update | null>;
  open: () => void;
}

/** Сам шукає нову версію: після запуску й кожні кілька годин. Без інтернету мовчить. */
export function useUpdates(info: AppInfo | null, notify: (message: string) => void) {
  const [update, setUpdate] = useState<Update | null>(null);
  const [shown, setShown] = useState(false);
  const checked = useRef(0);
  const version = info?.version;
  const supported = info?.updates;

  const check = useCallback(async () => {
    checked.current = Date.now();
    const found = await api.checkUpdate(settings.beta);
    setUpdate(found);
    return found;
  }, []);

  useEffect(() => {
    if (!version) return;
    const last = localStorage.getItem(LAST);
    if (last && last !== version) notify(tr("Lumenis оновлено до версії {0}", version));
    localStorage.setItem(LAST, version);
  }, [version, notify]);

  useEffect(() => {
    if (!supported) return;
    const attempt = () => {
      if (Date.now() - checked.current < HOURS * 3_600_000) return;
      // Вікно оновлення показує вже знайдене, і воно не повинно зникнути під руками.
      if (document.querySelector("dialog[open]")) return;
      check().catch(() => {
        // Wi-Fi міг ще не під'єднатися: пробуємо за десять хвилин.
        checked.current = Date.now() - HOURS * 3_600_000 + 600_000;
      });
    };
    const first = window.setTimeout(attempt, 5000);
    // Щохвилини, бо під час сну комп'ютера довгий таймер стоїть.
    const timer = window.setInterval(attempt, 60_000);
    return () => {
      clearTimeout(first);
      clearInterval(timer);
    };
  }, [supported, check]);

  const open = useCallback(() => setShown(true), []);
  const dialog = shown && update && <UpdateDialog update={update} onClose={() => setShown(false)} />;
  return { update, check, open, dialog };
}

export function UpdateButton({ update, onClick }: { update: Update; onClick: () => void }) {
  const label = tr("Оновити до {0}", update.version);
  return (
    <button className="button primary update-button" title={label} aria-label={label} onClick={onClick}>
      <Download size={16} />
      <span className="label">{label}</span>
    </button>
  );
}

function UpdateDialog({ update, onClose }: { update: Update; onClose: () => void }) {
  const [stage, setStage] = useState<"idle" | "download" | "install">("idle");
  const [percent, setPercent] = useState(0);
  const [error, setError] = useState("");
  const busy = stage !== "idle";

  useEffect(() => {
    const listening = [
      listen<number>("update-progress", (e) => setPercent(e.payload)),
      listen("update-stage", () => setStage("install")),
    ];
    return () => listening.forEach((l) => void l.then((stop) => stop()));
  }, []);

  const install = async () => {
    setError("");
    setPercent(0);
    setStage("download");
    try {
      await savePages();
      // Якщо все вдалося, Lumenis перезапускається і сюди вже не повертається.
      await api.installUpdate();
    } catch (e) {
      setError(String(e));
      setStage("idle");
    }
  };

  // У списку змін кожен рядок починається з «- », решта — звичайний текст.
  const lines = update.notes.split("\n").map((l) => l.trim()).filter(Boolean);
  return (
    <Dialog
      title={`Lumenis ${update.version}`}
      subtitle={tr("Доступна нова версія")}
      onClose={() => !busy && onClose()}
      footer={
        <>
          <button className="button" disabled={busy} onClick={onClose}>
            {tr("Пізніше")}
          </button>
          <button className="button primary" disabled={busy} onClick={install}>
            {stage === "download" ? tr("Завантажую… {0} %", percent) : stage === "install" ? tr("Встановлюю…") : tr("Оновити й перезапустити")}
          </button>
        </>
      }
    >
      {lines.length > 0 && (
        <ul className="changes">
          {lines.map((line, i) => (
            <li key={i}>{line.replace(/^- /, "")}</li>
          ))}
        </ul>
      )}
      <p className="muted small">
        {tr("Система запитає пароль адміністратора. Перед встановленням Lumenis збереже копію бази у папці даних.")}
      </p>
      {error && (
        <p className="error selectable preserve" role="alert">
          {error}
        </p>
      )}
    </Dialog>
  );
}

/** Розділ у Налаштуваннях. */
export function UpdateSettings() {
  const { info, updates, changeSettings } = useApp();
  const { update, check, open } = updates;
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState("");

  const look = async () => {
    setBusy(true);
    setResult("");
    try {
      if (!(await check())) setResult(tr("Це найновіша версія"));
    } catch (e) {
      setResult(String(e));
    } finally {
      setBusy(false);
    }
  };

  if (!info.updates) return null;
  return (
    <section>
      <h2>{tr("Оновлення")}</h2>
      <ul className="rows">
        <Row
          title={`Lumenis ${info.version}`}
          text={update ? tr("Доступна версія {0}", update.version) : result || tr("Нові версії Lumenis шукає сам")}
        >
          {update ? (
            <button className="button primary" onClick={open}>
              {tr("Що нового")}
            </button>
          ) : (
            <button className="button" disabled={busy} onClick={look}>
              {busy ? tr("Перевіряю…") : tr("Перевірити")}
            </button>
          )}
        </Row>
        <Row title={tr("Бета-версії")} text={tr("Приходять раніше, але в них можуть бути помилки")}>
          <Segmented
            value={settings.beta ? "on" : "off"}
            options={[
              ["on", tr("Так")],
              ["off", tr("Ні")],
            ]}
            onChange={(value) => {
              changeSettings({ beta: value === "on" });
              void look();
            }}
          />
        </Row>
      </ul>
    </section>
  );
}
