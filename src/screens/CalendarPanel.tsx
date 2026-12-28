import { api, type CalendarEvent, type Task } from "../lib/api";
import { dayMonth, today, weekday } from "../lib/dates";
import { kindName, kindAndPlace } from "../lib/labels";
import { useAction, useApp } from "../lib/state";
import { JoinButton } from "../ui/JoinButton";
import { TaskRow } from "./TaskRow";
import { tr } from "../lib/i18n";

export function DayPanel(props: {
  date: string;
  events: CalendarEvent[];
  deadlines: Task[];
  onSelect: (event: CalendarEvent) => void;
  onOpenTask: (task: Task) => void;
}) {
  const { subjects } = useApp();
  return (
    <>
      <h2>{weekday(props.date)}</h2>
      <p className="muted small">{dayMonth(props.date)}</p>
      {props.events.length + props.deadlines.length === 0 && (
        <p className="muted" style={{ marginTop: "var(--space-4)" }}>
          {tr("Подій немає.")}
        </p>
      )}
      <ul className="rows">
        {props.events.map((e) => (
          <li key={e.id}>
            <button data-color={e.color ?? 0} onClick={() => props.onSelect(e)}>
              <span className="dot" />
              <span className="grow">
                <div className="secondary small">
                  {e.start} – {e.end}
                </div>
                <div>{e.title}</div>
                <div className="muted small">{kindAndPlace(e)}</div>
              </span>
            </button>
          </li>
        ))}
      </ul>
      {props.deadlines.length > 0 && (
        <>
          <h3 style={{ marginTop: "var(--space-5)" }}>{tr("Дедлайни")}</h3>
          <ul className="rows">
            {props.deadlines.map((t) => (
              <TaskRow
                key={t.id}
                task={t}
                note={[t.due_time, subjects.find((s) => s.id === t.subject_id)?.name].filter(Boolean).join(" · ")}
                onOpen={() => props.onOpenTask(t)}
                hideDue
              />
            ))}
          </ul>
        </>
      )}
    </>
  );
}

function Detail(props: { label: string; children: React.ReactNode; warning?: boolean }) {
  return (
    <div>
      <dt>{props.label}</dt>
      <dd className={props.warning ? "warning selectable" : "selectable"}>{props.children}</dd>
    </div>
  );
}

export function EventPanel(props: { event: CalendarEvent; onEdit: () => void; onBack?: () => void }) {
  const { event: e } = props;
  const { go } = useApp();
  const act = useAction();
  const passed = e.date < today();
  // Після заняття кімната потрібна хіба заради запису, тож стала вже не цікава.
  const others = passed ? e.rooms.filter((r) => r.dated) : e.rooms.slice(1);
  return (
    <div className="details" data-color={e.color ?? 0}>
      {props.onBack && (
        <button className="link small" onClick={props.onBack}>
          {tr("← Усі події дня")}
        </button>
      )}
      <div style={{ display: "flex", gap: "var(--space-3)" }}>
        <span className="dot" />
        <h2>{e.title}</h2>
      </div>
      <dl className="details">
        <Detail label={tr("Тип")}>
          {kindName(e.kind).title}
          {e.online && tr(" · онлайн")}
        </Detail>
        <Detail label={tr("Коли")}>
          {weekday(e.date)}, {dayMonth(e.date)} · {e.start} – {e.end}
        </Detail>
        {e.usual_time && (
          <Detail label={tr("Зміна часу")} warning>
            {tr("Цього дня інший час, зазвичай {0}", e.usual_time)}
          </Detail>
        )}
        {e.room && <Detail label={tr("Аудиторія")}>{e.room}</Detail>}
        {e.teacher && <Detail label={tr("Викладач")}>{e.teacher}</Detail>}
        {e.shared_with.length > 0 && <Detail label={tr("Разом з")}>{e.shared_with.join(", ")}</Detail>}
        {e.note && <Detail label={tr("Примітка")}>{e.note}</Detail>}
        <Detail label={tr("Джерело")}>
          {!e.imported && tr("Створено вручну")}
          {e.imported && (e.edited ? tr("Імпорт, змінено вручну") : tr("Імпорт .xlsx"))}
        </Detail>
      </dl>
      {!passed && <JoinButton event={e} />}
      {others.length > 0 && (
        <div className="rooms small">
          <span className="muted">{passed ? tr("Кімната заняття") : tr("Інші кімнати")}</span>
          {others.map((r) => (
            <button key={r.url} className="link" onClick={() => act(() => api.openUrl(r.url))}>
              {r.name || tr("Власне посилання")}
            </button>
          ))}
        </div>
      )}
      <button className="button" onClick={props.onEdit}>
        {tr("Змінити")}
      </button>
      {e.subject_id && (
        <button className="button" onClick={() => go({ screen: "subjects", subject: e.subject_id! })}>
          {tr("Відкрити предмет")}
        </button>
      )}
    </div>
  );
}
