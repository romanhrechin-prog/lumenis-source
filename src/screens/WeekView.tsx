import { useEffect, useRef } from "react";
import type { CalendarEvent, Task } from "../lib/api";
import { addDays, clock, isWeekend, iso, minutes, parse, today, weekday, weekdayName } from "../lib/dates";
import { kindAndPlace, shortGroup } from "../lib/labels";
import { useApp, useNow } from "../lib/state";
import { tr } from "../lib/i18n";

interface Placed {
  event: CalendarEvent;
  lane: number;
  lanes: number;
}

/** Події, що перетинаються в часі, стають поруч у кілька смуг. */
function arrange(events: CalendarEvent[]): Placed[] {
  const placed: Placed[] = [];
  let cluster: Placed[] = [];
  let laneEnds: number[] = [];
  const close = () => {
    for (const p of cluster) p.lanes = laneEnds.length;
    placed.push(...cluster);
    cluster = [];
    laneEnds = [];
  };
  for (const event of events) {
    const start = minutes(event.start);
    if (laneEnds.every((end) => end <= start)) close();
    let lane = laneEnds.findIndex((end) => end <= start);
    if (lane < 0) lane = laneEnds.length;
    laneEnds[lane] = minutes(event.end);
    cluster.push({ event, lane, lanes: 1 });
  }
  close();
  return placed;
}

/** Розклад за годинами: стовпчик на кожен день. Для тижня й для одного дня. */
export function TimeGrid(props: {
  days: string[];
  events: CalendarEvent[];
  deadlines: Task[];
  selected: number | null;
  onSelect: (event: CalendarEvent) => void;
  onOpenTask: (task: Task) => void;
  /** Клік на назві дня. */
  onOpenDay?: (date: string) => void;
}) {
  const { days, events, deadlines } = props;
  const { subjects } = useApp();
  const moment = useNow();
  const now = iso(moment);
  const time = minutes(clock(moment));

  const first = Math.min(8, ...events.map((e) => Math.floor(minutes(e.start) / 60)));
  const last = Math.max(20, ...events.map((e) => Math.ceil(minutes(e.end) / 60)));
  const hours = Array.from({ length: last - first + 1 }, (_, i) => first + i);
  const at = (min: number) => `calc(${(min - first * 60) / 60} * var(--hour-height))`;

  return (
    <div className="week" style={{ "--days": days.length, "--hours": last - first } as React.CSSProperties}>
      <div className="week-head">
        <span />
        {days.map((d) => (
          <div key={d} className={d === now ? "today" : undefined}>
            {props.onOpenDay ? (
              <button title={tr("Показати цей день")} onClick={() => props.onOpenDay!(d)}>
                {weekdayName(d)} <span className="day-number">{parse(d).getDate()}</span>
              </button>
            ) : (
              <>
                {weekday(d)} <span className="day-number">{parse(d).getDate()}</span>
              </>
            )}
          </div>
        ))}
      </div>
      {deadlines.length > 0 && (
        <div className="week-head week-deadlines">
          <span className="muted">⚑</span>
          {days.map((d) => (
            <div key={d}>
              {deadlines
                .filter((t) => t.due_date === d)
                .map((t) => (
                  <button
                    key={t.id}
                    className={t.status === "done" ? "chip done" : "chip"}
                    data-color={subjects.find((s) => s.id === t.subject_id)?.color ?? 0}
                    title={tr("Дедлайн: {0}", t.title)}
                    onClick={() => props.onOpenTask(t)}
                  >
                    {t.due_time} {t.title}
                  </button>
                ))}
            </div>
          ))}
        </div>
      )}
      <div className="week-scroll">
        <div className="week-body">
          {hours.map((h) => (
            <div key={h} className="hour-line" style={{ top: at(h * 60) }}>
              <span>{String(h).padStart(2, "0")}:00</span>
            </div>
          ))}
          <span />
          {days.map((day) => (
            <div className="week-day" key={day}>
              {day === now && time >= first * 60 && time <= last * 60 && (
                <span className="now-line" style={{ top: at(time) }} />
              )}
              {arrange(events.filter((e) => e.date === day)).map(({ event: e, lane, lanes }) => {
                const length = minutes(e.end) - minutes(e.start);
                const classes = [
                  "week-event",
                  length < 90 && "short",
                  e.id === props.selected && "selected",
                ];
                return (
                  <button
                    key={e.id}
                    className={classes.filter(Boolean).join(" ")}
                    data-color={e.color ?? 0}
                    title={e.usual_time ? tr("{0}: цього дня інший час", e.title) : e.title}
                    style={{
                      top: at(minutes(e.start)),
                      height: `calc(${length / 60} * var(--hour-height) - 2px)`,
                      left: `calc(${(lane / lanes) * 100}% + 3px)`,
                      width: `calc(${100 / lanes}% - 6px)`,
                    }}
                    onClick={() => props.onSelect(e)}
                  >
                    <strong>{e.title}</strong>
                    <div className={e.usual_time ? "warning" : undefined}>
                      {e.start} – {e.end}
                    </div>
                    {length >= 60 && <div>{kindAndPlace(e)}</div>}
                    {e.shared_with.length === 1 && (
                      <span className="tag">{tr("разом з {0}", shortGroup(e.shared_with[0]))}</span>
                    )}
                  </button>
                );
              })}
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}

export function WeekView(props: Omit<Parameters<typeof TimeGrid>[0], "days"> & { start: string }) {
  const { start, ...rest } = props;
  const week = Array.from({ length: 7 }, (_, i) => addDays(start, i));
  const hasWeekend =
    rest.events.some((e) => isWeekend(e.date)) || rest.deadlines.some((t) => isWeekend(t.due_date!));
  const view = useRef<HTMLDivElement>(null);
  const now = today();
  // У вузькому вікні тиждень ширший за екран: показуємо сьогоднішній день.
  useEffect(() => {
    const { scrollWidth } = view.current!;
    view.current!.scrollLeft = week.includes(now) ? (scrollWidth * (week.indexOf(now) - 1)) / 7 : 0;
  }, [start, now, hasWeekend]);
  return (
    <div className="week-view" ref={view}>
      <TimeGrid {...rest} days={hasWeekend ? week : week.filter((d) => !isWeekend(d))} />
      {!hasWeekend && <p className="muted small">{tr("Сб–Нд без занять")}</p>}
    </div>
  );
}
