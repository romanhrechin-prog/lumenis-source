import { ChevronLeft, ChevronRight } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import type { CalendarEvent, Task } from "../lib/api";
import {
  addDays,
  addMonths,
  clampToSemester,
  dayMonth,
  full,
  monthTitle,
  monthWeeks,
  semesterWeek,
  today,
  weekday,
  weekStart,
  weekTitle,
} from "../lib/dates";
import { useSlide } from "../lib/motion";
import { useApp, useEvents } from "../lib/state";
import { Empty, PageHeader, Segmented } from "../ui";
import { DayPanel, EventPanel } from "./CalendarPanel";
import { EventDialog } from "./EventDialog";
import { ImportDialog, pickScheduleFile } from "./ImportDialog";
import { MonthView } from "./MonthView";
import { TaskDialog } from "./TaskDialog";
import { TimeGrid, WeekView } from "./WeekView";
import { tr } from "../lib/i18n";

type Mode = "month" | "week" | "day";
const MODE_KEY = "calendar-mode";

export function CalendarScreen(props: { date?: string; event?: number }) {
  const { semester, tasks, notify, remember } = useApp();
  const [mode, setMode] = useState<Mode>(() => {
    const saved = localStorage.getItem(MODE_KEY);
    return saved === "month" || saved === "day" ? saved : "week";
  });
  const [date, setDate] = useState(() => props.date ?? clampToSemester(semester, today()));
  const [selected, setSelected] = useState<number | null>(props.event ?? null);
  const [editing, setEditing] = useState<CalendarEvent | "new" | null>(null);
  const [task, setTask] = useState<Task | null>(null);
  const [importPath, setImportPath] = useState<string | null>(null);

  useEffect(() => remember({ screen: "calendar", date, event: selected ?? undefined }), [date, selected, remember]);

  const weeks = monthWeeks(date);
  const start = weekStart(date);
  const [from, to] =
    mode === "month"
      ? [weeks[0][0], weeks[weeks.length - 1][6]]
      : mode === "week"
        ? [start, addDays(start, 6)]
        : [date, date];
  const events = useEvents(from, to);
  const deadlines = tasks.filter((t) => t.due_date && t.due_date >= from && t.due_date <= to);
  const event = events.find((e) => e.id === selected);

  const view = useRef<HTMLDivElement>(null);
  useSlide(view, `${mode} ${from}`, from);

  const move = (step: number) => {
    setSelected(null);
    setDate(mode === "month" ? addMonths(date, step) : addDays(date, mode === "week" ? step * 7 : step));
  };
  const changeMode = (next: Mode) => {
    localStorage.setItem(MODE_KEY, next);
    setMode(next);
  };
  const startImport = async () => {
    try {
      setImportPath(await pickScheduleFile());
    } catch (e) {
      notify(String(e));
    }
  };

  const schedule = {
    events,
    deadlines,
    selected,
    onOpenTask: setTask,
    onSelect: (e: CalendarEvent) => {
      setSelected(e.id);
      setDate(e.date);
    },
  };
  const { current } = semesterWeek(semester, start);
  const subtitle = [
    mode === "month"
      ? monthTitle(date)
      : tr("{0} · тиждень {1}", mode === "week" ? weekTitle(start) : `${weekday(date)}, ${dayMonth(date)}`, current),
    semester.last_import && tr("Останній імпорт розкладу: {0}", full(semester.last_import)),
  ]
    .filter(Boolean)
    .join(" · ");

  return (
    <div className="page calendar-page">
      <PageHeader title={tr("Календар")} subtitle={subtitle} calendar={false}>
        <button className="button" onClick={startImport}>
          {tr("Імпорт .xlsx")}
        </button>
        <button className="button primary" onClick={() => setEditing("new")}>
          {tr("+ Нова подія")}
        </button>
      </PageHeader>
      <div className="toolbar">
        <Segmented
          value={mode}
          options={[
            ["month", tr("Місяць")],
            ["week", tr("Тиждень")],
            ["day", tr("День")],
          ]}
          onChange={changeMode}
        />
        <button className="button icon" aria-label={tr("Назад")} onClick={() => move(-1)}>
          <ChevronLeft size={16} />
        </button>
        <button className="button icon" aria-label={tr("Вперед")} onClick={() => move(1)}>
          <ChevronRight size={16} />
        </button>
        <button
          className="button"
          onClick={() => {
            setSelected(null);
            setDate(today());
          }}
        >
          {tr("Сьогодні")}
        </button>
      </div>
      {!semester.last_import && events.length === 0 && deadlines.length === 0 ? (
        <Empty title={tr("Розкладу ще немає")} text={tr("Завантаж файл .xlsx з особистого кабінету. Перед збереженням ти побачиш, що саме знайдено.")}>
          <button className="button primary" onClick={startImport}>
            {tr("Вибрати файл")}
          </button>
        </Empty>
      ) : (
        <div ref={view} className={mode === "day" && !event ? "calendar alone" : "calendar"}>
          {mode === "month" ? (
            <MonthView weeks={weeks} events={events} deadlines={deadlines} selected={date} onSelect={(d) => {
              setSelected(null);
              setDate(d);
            }} />
          ) : mode === "week" ? (
            <WeekView
              {...schedule}
              start={start}
              onOpenDay={(day) => {
                setSelected(null);
                setDate(day);
                changeMode("day");
              }}
            />
          ) : (
            <TimeGrid {...schedule} days={[date]} />
          )}
          {(mode !== "day" || event) && (
            <aside className="panel">
              {event ? (
                <EventPanel
                  event={event}
                  onEdit={() => setEditing(event)}
                  onBack={mode === "week" ? undefined : () => setSelected(null)}
                />
              ) : (
                <DayPanel
                  date={date}
                  events={events.filter((e) => e.date === date)}
                  deadlines={deadlines.filter((t) => t.due_date === date)}
                  onSelect={(e) => setSelected(e.id)}
                  onOpenTask={setTask}
                />
              )}
            </aside>
          )}
        </div>
      )}
      {editing && (
        <EventDialog event={editing === "new" ? undefined : editing} date={date} onClose={() => setEditing(null)} />
      )}
      {task && <TaskDialog task={task} subject={task.subject_id} onClose={() => setTask(null)} />}
      {importPath && (
        <ImportDialog
          path={importPath}
          onClose={(firstDate) => {
            setImportPath(null);
            const now = clampToSemester(semester, today());
            if (firstDate) setDate(firstDate > now ? firstDate : now);
          }}
        />
      )}
    </div>
  );
}
