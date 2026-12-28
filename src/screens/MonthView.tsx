import type { CalendarEvent, Task } from "../lib/api";
import { parse, today, weekdayName } from "../lib/dates";
import { useApp } from "../lib/state";
import { tr } from "../lib/i18n";

const VISIBLE = 3;

export function MonthView(props: {
  weeks: string[][];
  events: CalendarEvent[];
  deadlines: Task[];
  selected: string;
  onSelect: (date: string) => void;
}) {
  const month = props.selected.slice(0, 7);
  const now = today();
  const { subjects } = useApp();
  const color = (task: Task) => subjects.find((s) => s.id === task.subject_id)?.color ?? 0;
  return (
    <div className="month">
      <div className="month-row names">
        {props.weeks[0].map((d) => (
          <span key={d}>{weekdayName(d)}</span>
        ))}
      </div>
      {props.weeks.map((week) => (
        <div className="month-row" key={week[0]}>
          {week.map((day) => {
            const deadlines = props.deadlines
              .filter((t) => t.due_date === day)
              .map((t) => ({ key: `t${t.id}`, text: `⚑ ${t.title}`, color: color(t), done: t.status === "done" }));
            const lessons = props.events
              .filter((e) => e.date === day)
              .map((e) => ({ key: `e${e.id}`, text: `${e.start} ${e.title}`, color: e.color ?? 0, done: false }));
            // Дедлайни перші, щоб не сховалися за «ще».
            const events = [...deadlines, ...lessons];
            // Якщо зайва лише одна подія, показуємо її замість «ще 1».
            const shown = events.length <= VISIBLE + 1 ? events : events.slice(0, VISIBLE);
            const classes = [
              "month-day",
              day.slice(0, 7) !== month && "outside",
              day === props.selected && "selected",
              day === now && "today",
            ];
            return (
              <button key={day} className={classes.filter(Boolean).join(" ")} onClick={() => props.onSelect(day)}>
                <span className="day-number">{parse(day).getDate()}</span>
                {shown.map((e) => (
                  <span key={e.key} className={e.done ? "chip done" : "chip"} data-color={e.color}>
                    {e.text}
                  </span>
                ))}
                {events.length > shown.length && (
                  <span className="muted small">{tr("ще {0}", events.length - shown.length)}</span>
                )}
              </button>
            );
          })}
        </div>
      ))}
    </div>
  );
}
