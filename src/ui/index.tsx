import { Settings, X } from "lucide-react";
import { type FormEvent, type MouseEvent, type ReactNode, useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type { Subject } from "../lib/api";
import { useLeave } from "../lib/motion";
import { type Route, useApp } from "../lib/state";
import { Bell } from "./Bell";
import { CalendarButton } from "./CalendarButton";
import { tr } from "../lib/i18n";

export function PageHeader(props: {
  title: string;
  subtitle?: string;
  /** Шлях над назвою до цієї сторінки. */
  crumbs?: [string, Route][];
  /** Кнопка з міні-календарем; на самому Календарі вона зайва. */
  calendar?: boolean;
  /** Предмет, заняття якого показує міні-календар; без нього — усі. */
  subject?: Subject;
  children?: ReactNode;
}) {
  const { go } = useApp();
  return (
    <header className="page-header" data-tauri-drag-region>
      <div data-tauri-drag-region>
        {props.crumbs && (
          <nav className="crumbs">
            {props.crumbs.map(([label, route]) => (
              <span key={label}>
                <button className="link ellipsis" onClick={() => go(route)}>
                  {label}
                </button>
                {" / "}
              </span>
            ))}
          </nav>
        )}
        <h1>{props.title}</h1>
        {props.subtitle && <p className="secondary">{props.subtitle}</p>}
      </div>
      <div className="page-actions">
        {props.children}
        {props.calendar !== false && <CalendarButton subject={props.subject} />}
        <Bell />
        <button className="button icon plain" aria-label={tr("Налаштування")} onClick={() => go("settings")}>
          <Settings size={20} />
        </button>
      </div>
    </header>
  );
}

/** Чи закриває ця подія меню. Esc при цьому вважається використаним і назад уже не веде. */
function leaves(e: Event, menu: HTMLElement | null): boolean {
  if (!(e instanceof KeyboardEvent)) return !menu?.contains(e.target as Node);
  if (e.key !== "Escape") return false;
  e.preventDefault();
  return true;
}

/** Меню під кнопкою: закривається кліком поза ним або Esc. */
export function usePopover() {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const close = (e: Event) => {
      if (leaves(e, ref.current)) setOpen(false);
    };
    document.addEventListener("pointerdown", close);
    document.addEventListener("keydown", close);
    return () => {
      document.removeEventListener("pointerdown", close);
      document.removeEventListener("keydown", close);
    };
  }, [open]);
  return { open, setOpen, ref };
}

export interface MenuPoint {
  x: number;
  y: number;
}

/** Де відкрити меню: під курсором, а якщо його викликали з клавіатури — на самому елементі. */
export function menuPoint(e: MouseEvent): MenuPoint {
  e.preventDefault();
  if (e.clientX || e.clientY) return { x: e.clientX, y: e.clientY };
  const { left, top } = e.currentTarget.getBoundingClientRect();
  return { x: left + 16, y: top + 16 };
}

/** Меню правої кнопки миші. Закривається вибором, кліком поза ним, прокруткою або Esc. */
export function ContextMenu(props: { at: MenuPoint; label: string; onClose: () => void; children: ReactNode }) {
  const { at } = props;
  const ref = useRef<HTMLDivElement>(null);
  const close = useRef(props.onClose);
  close.current = props.onClose;
  // Біля краю вікна меню зсувається, щоб уміститися.
  useLayoutEffect(() => {
    const menu = ref.current!;
    menu.style.left = `${Math.max(8, Math.min(at.x, window.innerWidth - menu.offsetWidth - 8))}px`;
    menu.style.top = `${Math.max(8, Math.min(at.y, window.innerHeight - menu.offsetHeight - 8))}px`;
    menu.querySelector("button")?.focus({ preventScroll: true });
  }, [at]);
  useEffect(() => {
    const leave = (e: Event) => {
      if (leaves(e, ref.current)) close.current();
    };
    const events = ["pointerdown", "keydown", "scroll"];
    events.forEach((name) => document.addEventListener(name, leave, true));
    return () => events.forEach((name) => document.removeEventListener(name, leave, true));
  }, []);
  return createPortal(
    <div ref={ref} className="menu context" role="menu" aria-label={props.label} onClick={props.onClose}>
      {props.children}
    </div>,
    document.body,
  );
}

/** Велика назва сторінки: змінюється на місці, порожньою бути не може. */
export function TitleInput(props: { value: string; label: string; fresh?: boolean; onSave: (title: string) => void }) {
  const [title, setTitle] = useState(props.value);
  useEffect(() => setTitle(props.value), [props.value]);
  const save = () => {
    const next = title.trim();
    if (!next) return setTitle(props.value);
    if (next !== props.value) props.onSave(next);
  };
  return (
    <input
      className="topic-title"
      aria-label={props.label}
      value={title}
      autoFocus={props.fresh}
      onFocus={(e) => props.fresh && e.currentTarget.select()}
      onChange={(e) => setTitle(e.target.value)}
      onBlur={save}
      onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
    />
  );
}

export function Segmented<T extends string>(props: {
  value: T;
  options: [T, string][];
  onChange: (value: T) => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const row = ref.current!;
    const place = () => {
      const active = row.querySelector<HTMLElement>("[aria-pressed=true]");
      row.style.setProperty("--thumb-left", `${active?.offsetLeft ?? 0}px`);
      row.style.setProperty("--thumb-width", `${active?.offsetWidth ?? 0}px`);
    };
    place();
    const resized = new ResizeObserver(place);
    for (const button of row.children) resized.observe(button, { box: "border-box" });
    // Уперше підкладка стає на місце без руху.
    const frame = requestAnimationFrame(() => row.setAttribute("data-ready", ""));
    return () => {
      resized.disconnect();
      cancelAnimationFrame(frame);
    };
  }, [props.value, props.options.length]);
  return (
    <div ref={ref} className="segmented sliding">
      {props.options.map(([value, label]) => (
        <button key={value} type="button" aria-pressed={value === props.value} onClick={() => props.onChange(value)}>
          {label}
        </button>
      ))}
    </div>
  );
}

export function Field(props: { label: string; children: ReactNode }) {
  return (
    <label className="field">
      <span>{props.label}</span>
      {props.children}
    </label>
  );
}

export function Empty(props: { title: string; text: string; children?: ReactNode }) {
  return (
    <div className="empty">
      <h2>{props.title}</h2>
      <p className="secondary">{props.text}</p>
      {props.children}
    </div>
  );
}

/** Модальне вікно. Esc і хрестик закривають його. */
export function Dialog(props: {
  title: string;
  subtitle?: string;
  width?: number;
  onClose: () => void;
  footer?: ReactNode;
  children: ReactNode;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  useLeave(ref, { opacity: 0, scale: 0.98 });
  useEffect(() => {
    const dialog = ref.current!;
    if (dialog.open) return;
    dialog.showModal();
    // Без цього браузер ставить фокус на хрестик.
    (dialog.querySelector<HTMLElement>("form input") ?? dialog).focus();
  }, []);
  return (
    <dialog
      ref={ref}
      tabIndex={-1}
      style={{ "--dialog-width": `${props.width ?? 520}px` } as React.CSSProperties}
      onCancel={(e) => {
        e.preventDefault();
        props.onClose();
      }}
    >
      <div className="dialog-header">
        <div>
          <h2>{props.title}</h2>
          {props.subtitle && <p className="secondary small">{props.subtitle}</p>}
        </div>
        <button aria-label={tr("Закрити")} onClick={props.onClose}>
          <X size={18} />
        </button>
      </div>
      <div className="dialog-body">{props.children}</div>
      {props.footer && <div className="dialog-footer">{props.footer}</div>}
    </dialog>
  );
}

/** Вікно з полями: зберігає, показує помилку, видаляє після підтвердження. */
export function FormDialog(props: {
  title: string;
  subtitle?: string;
  submit?: string;
  onSave: () => Promise<unknown>;
  onDelete?: () => Promise<unknown>;
  /** Що зникне разом із записом. */
  deleteWarning?: string;
  onClose: () => void;
  children: ReactNode;
}) {
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  // Поверх вікна завдання може відкритися вікно оцінки, тож форм буває дві.
  const form = useId();
  const [confirming, setConfirming] = useState(false);

  const run = async (action: () => Promise<unknown>) => {
    setBusy(true);
    setError("");
    try {
      await action();
      props.onClose();
    } catch (e) {
      setError(String(e));
      setBusy(false);
    }
  };
  const save = (e: FormEvent) => {
    e.preventDefault();
    run(props.onSave);
  };

  return (
    <Dialog
      title={props.title}
      subtitle={props.subtitle}
      onClose={props.onClose}
      footer={
        confirming ? (
          <>
            <span className="grow">{props.deleteWarning ?? tr("Видалити? Цю дію не можна скасувати.")}</span>
            <button className="button" onClick={() => setConfirming(false)}>
              {tr("Ні")}
            </button>
            <button className="button danger" disabled={busy} onClick={() => run(props.onDelete!)}>
              {tr("Видалити")}
            </button>
          </>
        ) : (
          <>
            {props.onDelete && (
              <button className="button plain danger" onClick={() => setConfirming(true)}>
                {tr("Видалити")}
              </button>
            )}
            <span className="grow" />
            <button className="button" onClick={props.onClose}>
              {tr("Скасувати")}
            </button>
            <button className="button primary" form={form} disabled={busy}>
              {props.submit ?? tr("Зберегти")}
            </button>
          </>
        )
      }
    >
      <form id={form} onSubmit={save} style={{ display: "contents" }}>
        {props.children}
      </form>
      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
    </Dialog>
  );
}
