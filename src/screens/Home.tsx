import { type ReactNode, type RefObject, useLayoutEffect, useRef, useState } from "react";
import { api, type CalendarEvent, type Task } from "../lib/api";
import { addDays, clock, dayMonth, iso, minutes, semesterWeek, weekday, weekStart } from "../lib/dates";
import { eventsCount, kindName, kindAndPlace, mark, place, semesterAverage, STATUSES, subjectLabel, tasksCount } from "../lib/labels";
import { useApp, useEvents, useNow } from "../lib/state";
import { Empty, PageHeader } from "../ui";
import { JoinButton } from "../ui/JoinButton";
import { DateField } from "../ui/DateField";
import { Activity } from "./Activity";
import { SubjectTile } from "./Subjects";
import { TaskDialog } from "./TaskDialog";
import { TaskRow } from "./TaskRow";
import { tr } from "../lib/i18n";

/** За скільки хвилин до онлайн-заняття з'являється «Підключитись». */
const JOIN_BEFORE = 10;
/** Скільки дедлайнів видно без прокрутки. */
const DEADLINES = 3;

/** Найменша висота поля швидкої нотатки. */
const QUICK = 110;

/** Розтягує поле нотатки так, щоб форма закінчувалася там, де й «Найближчі дедлайни». */
function useSameBottom(board: RefObject<HTMLDivElement | null>, shown: boolean) {
  useLayoutEffect(() => {
    if (!shown) return;
    const [main, side] = board.current!.children;
    const form = side.querySelector("form")!;
    const text = form.querySelector("textarea")!;
    const fit = () => {
      const deadlines = main.querySelector(".deadlines")!.lastElementChild!.getBoundingClientRect();
      // У вузькому вікні колонки стоять одна під одною.
      const beside = side.getBoundingClientRect().left >= main.getBoundingClientRect().right;
      const gap = deadlines.bottom - form.getBoundingClientRect().bottom;
      text.style.height = beside ? `${Math.max(QUICK, text.offsetHeight + gap)}px` : "";
    };
    fit();
    const resized = new ResizeObserver(fit);
    for (const element of [main, form, ...main.querySelectorAll("section"), ...side.children]) resized.observe(element);
    return () => resized.disconnect();
  }, [shown]);
}

export function Home() {
  const { semester, subjects, tasks, go } = useApp();
  const now = useNow();
  const today = iso(now);
  const [task, setTask] = useState<Task | null>(null);
  const recent = [...subjects]
    .sort((a, b) => Number(b.pinned) - Number(a.pinned) || b.updated_at - a.updated_at)
    .slice(0, 6);

  const empty = subjects.length === 0 && !semester.last_import;
  const board = useRef<HTMLDivElement>(null);
  useSameBottom(board, !empty);

  return (
    <div className="page">
      <PageHeader title={tr("Головна панель")} subtitle={`${weekday(today)}, ${dayMonth(today)} ${today.slice(0, 4)}`} />
      {empty ? (
        <Empty
          title={tr("{0} ще порожній", semester.name)}
          text={tr("Відкрий Календар і натисни «Імпорт .xlsx», щоб завантажити свій розклад. Або підключи навчальну платформу, і Lumenis знайде його там.")}
        >
          <button className="button primary" onClick={() => go("calendar")}>
            {tr("До календаря")}
          </button>
          <button className="button" onClick={() => go({ screen: "settings", section: "sync" })}>
            {tr("Підключити платформу")}
          </button>
        </Empty>
      ) : (
        <div className="dashboard" ref={board}>
          <div>
            <section>
              <div className="section-title">
                <h2>{tr("Останні")}</h2>
                <button className="link" onClick={() => go("subjects")}>
                  {tr("Усі предмети: {0}", subjects.length)}
                </button>
              </div>
              <div className="tiles recent">
                {recent.map((s) => (
                  <SubjectTile key={s.id} subject={s} recent />
                ))}
              </div>
            </section>
            <div className="home">
              <Today now={now} onOpenTask={setTask} />
              <Deadlines tasks={tasks} today={today} onOpen={setTask} />
            </div>
            <Activity />
          </div>
          <aside>
            <Week tasks={tasks} today={today} />
            <QuickAdd />
          </aside>
        </div>
      )}
      {task && <TaskDialog key={task.id} task={task} subject={task.subject_id} onClose={() => setTask(null)} />}
    </div>
  );
}

function Today({ now, onOpenTask }: { now: Date; onOpenTask: (task: Task) => void }) {
  const { tasks, subjects, go } = useApp();
  const today = iso(now);
  const time = clock(now);
  const events = useEvents(today, addDays(today, 60));
  const todays = events.filter((e) => e.date === today);
  const next = events.find((e) => e.date > today);
  const deadlines = tasks.filter((t) => t.due_date === today && t.status !== "done");

  const near = (e: CalendarEvent) => minutes(e.start) - minutes(time) <= JOIN_BEFORE && time < e.end;
  const items = [
    ...todays.map((e) => ({ at: e.start, event: e, task: null })),
    // Термін без часу означає кінець дня.
    ...deadlines.map((t) => ({ at: t.due_time ?? "24:00", event: null, task: t })),
  ].sort((a, b) => a.at.localeCompare(b.at));

  return (
    <section>
      <div className="section-title">
        <h2>{tr("Сьогодні · {0}", dayMonth(today))}</h2>
        {todays.length > 0 && <span className="muted">{eventsCount(todays.length)}</span>}
      </div>
      {items.length === 0 && <p className="muted">{tr("Сьогодні вільно.")}</p>}
      <ul className="timeline today-list">
        {items.map(({ event, task }) => {
          if (task) {
            const subject = subjects.find((s) => s.id === task.subject_id);
            return (
              <li key={`t${task.id}`}>
                <button onClick={() => onOpenTask(task)}>
                  <span className="grow">
                    <div className="secondary small">{task.due_time ?? tr("До кінця дня")}</div>
                    <div>{task.title}</div>
                    <div className="muted small">{tr("{0} · дедлайн", subject?.name)}</div>
                  </span>
                </button>
              </li>
            );
          }
          const state = event.end <= time ? "past" : event.start <= time ? "current" : undefined;
          return (
            <li key={`e${event.id}`} className={state}>
              <button onClick={() => go({ screen: "calendar", date: today, event: event.id })}>
                <span className="grow">
                  <div className="secondary small">
                    {event.start} – {event.end}
                  </div>
                  <div>{event.title}</div>
                  <div className="muted small">{kindAndPlace(event)}</div>
                </span>
              </button>
              {near(event) && <JoinButton event={event} />}
            </li>
          );
        })}
      </ul>
      {todays.every((e) => e.end <= time) && next && (
        <p className="muted small next-lesson">
          {tr("Далі: {0}, {1}, {2} · {3} ({4})", weekday(next.date).toLowerCase(), dayMonth(next.date), next.start, next.title, [kindName(next.kind).short, place(next)].filter(Boolean).join(", "))}
        </p>
      )}
    </section>
  );
}

/** Видно перші `visible` рядків, решта гортається. Висоту міряємо, бо рядки бувають різні. */
function ScrollRows({ visible, children }: { visible: number; children: ReactNode }) {
  const ref = useRef<HTMLUListElement>(null);
  useLayoutEffect(() => {
    const list = ref.current!;
    const fit = () => {
      const [first, rest] = [list.children[0], list.children[visible]];
      list.style.maxHeight = rest
        ? `${rest.getBoundingClientRect().top - first.getBoundingClientRect().top}px`
        : "";
    };
    fit();
    const resized = new ResizeObserver(fit);
    for (const row of list.children) resized.observe(row);
    return () => resized.disconnect();
  }, [visible, children]);
  return (
    <ul ref={ref} className="rows scroll-rows">
      {children}
    </ul>
  );
}

function Deadlines(props: { tasks: Task[]; today: string; onOpen: (task: Task) => void }) {
  const { subjects } = useApp();
  const { today } = props;
  const last = addDays(today, 7);
  // Щойно виконане лишається до кінця дня, щоб випадкову позначку можна було зняти.
  const near = props.tasks.filter(
    (t) => t.due_date && t.due_date <= last && (t.status !== "done" || t.completed_on === today),
  );
  return (
    <section className="deadlines">
      <div className="section-title">
        <h2>{tr("Найближчі дедлайни (7 днів)")}</h2>
        {near.length > DEADLINES && <span className="muted">{tasksCount(near.length)}</span>}
      </div>
      {near.length === 0 && <p className="muted">{tr("На цей тиждень нічого здавати.")}</p>}
      <ScrollRows visible={DEADLINES}>
        {near.map((t) => (
          <TaskRow
            key={t.id}
            task={t}
            note={`${subjects.find((s) => s.id === t.subject_id)?.name} · ${STATUSES[t.status]}`}
            onOpen={() => props.onOpen(t)}
          />
        ))}
      </ScrollRows>
    </section>
  );
}

function Week({ tasks, today }: { tasks: Task[]; today: string }) {
  const { semester, subjects } = useApp();
  const average = semesterAverage(subjects);
  const start = weekStart(today);
  const end = addDays(start, 6);
  const done = tasks.filter((t) => t.completed_on && t.completed_on >= start && t.completed_on <= end).length;
  const left = tasks.filter((t) => t.status !== "done" && t.due_date && t.due_date <= end).length;
  const { current, total } = semesterWeek(semester, today);
  return (
    <section>
      <div className="section-title">
        <h2>{tr("Тижневий огляд")}</h2>
      </div>
      <div className="pair">
        <div className="stat">
          <strong>{done}</strong>
          <span className="secondary small">{tr("Виконано завдань")}</span>
        </div>
        <div className="stat">
          <strong>{left}</strong>
          <span className="secondary small">{tr("Ще здати до {0}", dayMonth(end))}</span>
        </div>
        {average !== null && (
          <div className="stat average">
            <strong>{mark(average)}</strong>
            <span className="secondary small">{tr("Середній бал семестру")}</span>
          </div>
        )}
      </div>
      <p className="more secondary small">
        {tr("{0} · тиждень {1} з {2}", semester.name, current, total)}
      </p>
      <div className="progress thick">
        <span style={{ width: `${(current / total) * 100}%` }} />
      </div>
    </section>
  );
}

const TITLE_LENGTH = 80;

/** Перший рядок стає назвою, решта — текстом. Задовгий рядок лишається в тексті повністю. */
function split(text: string): { title: string; rest: string } {
  const [first, ...lines] = text.trim().split("\n");
  if (first.length <= TITLE_LENGTH) return { title: first, rest: lines.join("\n").trim() };
  return { title: `${first.slice(0, TITLE_LENGTH - 20).trimEnd()}…`, rest: text.trim() };
}

function QuickAdd() {
  const { semester, subjects, refresh, notify } = useApp();
  const [text, setText] = useState("");
  const [type, setType] = useState<"note" | "task">("note");
  const [subject, setSubject] = useState<number | null>(null);
  const [due, setDue] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const ready = text.trim() && (type === "note" || subject);

  const add = async () => {
    setBusy(true);
    const { title, rest } = split(text);
    try {
      if (type === "note") {
        await api.createNote(semester.id, { title, subject_id: subject, tags: [] }, rest);
      } else {
        await api.createTask(subject!, {
          topic_id: null,
          title,
          description: rest,
          due_date: due,
          due_time: null,
          status: "todo",
          priority: 1,
          remind_hours: null,
          subtasks: [],
        });
      }
      setText("");
      setDue(null);
      notify(type === "note" ? tr("Нотатку «{0}» збережено.", title) : tr("Завдання «{0}» додано до предмета.", title));
      await refresh();
    } catch (e) {
      notify(String(e));
    }
    setBusy(false);
  };

  return (
    <section>
      <div className="section-title">
        <h2>{tr("Швидка нотатка або завдання")}</h2>
      </div>
      <form
        className="quick"
        onSubmit={(e) => {
          e.preventDefault();
          add();
        }}
      >
        <textarea
          className="input"
          aria-label={tr("Текст")}
          placeholder={type === "note" ? tr("Перший рядок стане назвою…") : tr("Що треба зробити?")}
          value={text}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && e.ctrlKey && ready && !busy && add()}
        />
        <select className="input" aria-label={tr("Тип")} value={type} onChange={(e) => setType(e.target.value as "note")}>
          <option value="note">{tr("Нотатка")}</option>
          <option value="task">{tr("Завдання")}</option>
        </select>
        <select
          className="input"
          aria-label={tr("Предмет")}
          value={subject ?? ""}
          onChange={(e) => setSubject(e.target.value ? Number(e.target.value) : null)}
        >
          <option value="">{type === "note" ? tr("Без предмета") : tr("Вибери предмет")}</option>
          {subjects.map((s) => (
            <option key={s.id} value={s.id}>
              {subjectLabel(s.name, s.kind)}
            </option>
          ))}
        </select>
        {type === "task" && <DateField label={tr("Здати до")} value={due} onChange={setDue} />}
        <button className="button primary wide" disabled={!ready || busy}>
          {tr("Додати")}
        </button>
      </form>
    </section>
  );
}
