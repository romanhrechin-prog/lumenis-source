import { CalendarDays, ChevronLeft, ChevronRight } from "lucide-react";
import { type KeyboardEvent, type RefObject, useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import { addDays, addMonths, DATE_HINT, full, monthTitle, monthWeeks, parse, readDate, today, weekdayName } from "../lib/dates";
import { tr } from "../lib/i18n";

/**
 * Дата: її можна надрукувати або вибрати в календарі. `onChange` отримує `null`, доки надрукованого
 * не досить для дати, а форма з такою датою не збережеться.
 */
export function DateField(props: {
  label: string;
  value: string | null;
  onChange: (date: string | null) => void;
  required?: boolean;
  /** Тьмяне поле: дату ще не задано, і це нормально. */
  unset?: boolean;
  input?: RefObject<HTMLInputElement | null>;
}) {
  const { value, onChange } = props;
  const id = useId();
  const own = useRef<HTMLInputElement>(null);
  const input = props.input ?? own;
  const box = useRef<HTMLDivElement>(null);
  const [text, setText] = useState(value ? full(value) : "");
  const [open, setOpen] = useState(false);
  const [wrong, setWrong] = useState(false);

  // Дату могли змінити й поза полем. Те, що саме друкують, не чіпаємо.
  const typed = useRef(value);
  useEffect(() => {
    if (value === typed.current) return;
    typed.current = value;
    setText(value ? full(value) : "");
  }, [value]);

  useEffect(() => {
    const unfinished = text.trim() && !readDate(text);
    input.current!.setCustomValidity(unfinished ? tr("Неправильна дата") : "");
    if (!unfinished) setWrong(false);
  }, [text]);

  const set = (date: string | null) => {
    typed.current = date;
    onChange(date);
  };
  const type = (next: string) => {
    setText(next);
    set(readDate(next));
  };
  const pick = (date: string | null) => {
    setText(date ? full(date) : "");
    set(date);
    setOpen(false);
    input.current!.focus();
  };
  const press = (e: KeyboardEvent) => {
    if (e.key === "Escape" && open) {
      // Закривається лише календар, а не все вікно під ним.
      e.preventDefault();
      e.stopPropagation();
      setOpen(false);
    } else if (e.target === input.current && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
      e.preventDefault();
      if (e.altKey) return setOpen(e.key === "ArrowDown");
      const next = value ? addDays(value, e.key === "ArrowDown" ? 1 : -1) : today();
      setText(full(next));
      set(next);
    }
  };

  return (
    <div
      ref={box}
      className="field date-field"
      onKeyDown={press}
      onBlur={(e) => {
        if (box.current!.contains(e.relatedTarget)) return;
        setOpen(false);
        if (value) setText(full(value));
        else setWrong(!!text.trim());
      }}
    >
      <span id={id}>{props.label}</span>
      <div className="date-input">
        <input
          ref={input}
          className={props.unset ? "input unset" : "input"}
          aria-labelledby={id}
          aria-invalid={wrong || undefined}
          autoComplete="off"
          placeholder={DATE_HINT}
          required={props.required}
          value={text}
          onChange={(e) => type(e.target.value)}
          onClick={() => setOpen(true)}
          onInvalid={(e) => {
            // Замість системної підказки, яка не схожа на решту програми.
            e.preventDefault();
            setWrong(true);
            input.current!.focus();
          }}
        />
        <button
          type="button"
          aria-label={tr("Відкрити календар")}
          aria-expanded={open}
          onMouseDown={(e) => e.preventDefault()}
          onClick={() => {
            input.current!.focus();
            setOpen(!open);
          }}
        >
          <CalendarDays size={16} />
        </button>
      </div>
      {wrong && (
        <p className="error small" role="alert">
          {tr("Введи дату як {0}", full(today()))}
        </p>
      )}
      {open && <DatePicker anchor={input} value={value} clear={!props.required} onPick={pick} />}
    </div>
  );
}

function DatePicker(props: {
  anchor: RefObject<HTMLInputElement | null>;
  value: string | null;
  clear: boolean;
  onPick: (date: string | null) => void;
}) {
  const { value, onPick } = props;
  const ref = useRef<HTMLDivElement>(null);
  const now = today();
  const [month, setMonth] = useState(value ?? now);
  // Надрукована дата гортає календар до свого місяця.
  useEffect(() => {
    if (value) setMonth(value);
  }, [value]);

  // Верхній шар, бо вікно з полем обрізало б календар. Біля нижнього краю він відкривається вгору.
  useLayoutEffect(() => {
    const panel = ref.current!;
    panel.showPopover();
    const place = () => {
      const field = props.anchor.current!.getBoundingClientRect();
      const { offsetWidth: width, offsetHeight: height } = panel;
      const below = field.bottom + 6;
      const top = below + height + 8 <= window.innerHeight ? below : Math.max(8, field.top - height - 6);
      panel.style.top = `${top}px`;
      panel.style.left = `${Math.max(8, Math.min(field.left, window.innerWidth - width - 8))}px`;
    };
    place();
    const resized = new ResizeObserver(place);
    resized.observe(panel);
    window.addEventListener("resize", place);
    document.addEventListener("scroll", place, true);
    return () => {
      resized.disconnect();
      window.removeEventListener("resize", place);
      document.removeEventListener("scroll", place, true);
    };
  }, []);

  const weeks = monthWeeks(month);
  return (
    // Фокус лишається в полі, тож друкувати можна й з відкритим календарем.
    <div ref={ref} popover="manual" className="date-picker" onMouseDown={(e) => e.preventDefault()}>
      <div className="mini-head">
        <button
          type="button"
          className="button icon"
          aria-label={tr("Попередній місяць")}
          onClick={() => setMonth(addMonths(month, -1))}
        >
          <ChevronLeft size={15} />
        </button>
        <strong>{monthTitle(month)}</strong>
        <button
          type="button"
          className="button icon"
          aria-label={tr("Наступний місяць")}
          onClick={() => setMonth(addMonths(month, 1))}
        >
          <ChevronRight size={15} />
        </button>
      </div>
      <div className="mini-days">
        {weeks[0].map((d) => (
          <span key={d} className="muted small">
            {weekdayName(d)}
          </span>
        ))}
        {weeks.flat().map((d) => (
          <button
            key={d}
            type="button"
            className={[d === now && "now", d.slice(0, 7) !== month.slice(0, 7) && "outside"].filter(Boolean).join(" ")}
            aria-label={full(d)}
            aria-pressed={d === value}
            onClick={() => onPick(d)}
          >
            {parse(d).getDate()}
          </button>
        ))}
      </div>
      <div className="date-shortcuts">
        <button type="button" className="link small" onClick={() => onPick(now)}>
          {tr("Сьогодні")}
        </button>
        <button type="button" className="link small" onClick={() => onPick(addDays(now, 1))}>
          {tr("Завтра")}
        </button>
        <button type="button" className="link small" onClick={() => onPick(addDays(now, 7))}>
          {tr("Через тиждень")}
        </button>
        {props.clear && value && (
          <button type="button" className="link small" onClick={() => onPick(null)}>
            {tr("Очистити")}
          </button>
        )}
      </div>
    </div>
  );
}
