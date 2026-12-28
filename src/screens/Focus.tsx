import { useState } from "react";
import { api, type About, type Phase, type Session } from "../lib/api";
import { addDays, dayMonth, daysBetween, today, weekdayName, weekStart } from "../lib/dates";
import { duration, gradeValue, hours, mark, semesterAverage } from "../lib/labels";
import { useAction, useApp, useSessions } from "../lib/state";
import { countdown, useRemaining } from "../lib/timer";
import { FormDialog, PageHeader } from "../ui";
import { AboutFields } from "./AboutFields";
import { plural, tr } from "../lib/i18n";

const PAGE = 10;

export function FocusScreen() {
  const sessions = useSessions();
  return (
    <div className="page">
      <PageHeader title={tr("Фокус та прогрес")} subtitle={tr("Таймер сесій, облік навчального часу та успішність")} />
      <div className="focus">
        <TimerPanel sessions={sessions} />
        <div className="focus-side">
          <WeekHours sessions={sessions} />
          <LatestGrades />
        </div>
      </div>
      <History sessions={sessions} />
    </div>
  );
}

const CHOICE = "focus-about";
const EMPTY: About = { subject_id: null, task_id: null, note: "" };

/** Над чим іде або почнеться сесія. Предмети в кожному семестрі свої, тож і вибір теж. */
function useChoice(): [About, (about: About) => void] {
  const { semester, subjects, tasks, timer } = useApp();
  const key = `${CHOICE}-${semester.id}`;
  const [about, setAbout] = useState<About>(() => {
    if (timer?.phase === "focus" && timer.semester_id === semester.id) {
      return { subject_id: timer.subject_id, task_id: timer.task_id, note: timer.note };
    }
    try {
      return { ...EMPTY, ...JSON.parse(localStorage.getItem(key) ?? "{}") };
    } catch {
      return EMPTY;
    }
  });
  const save = (next: About) => {
    localStorage.setItem(key, JSON.stringify(next));
    setAbout(next);
  };
  // Вибране могли тим часом видалити.
  const subject = subjects.some((s) => s.id === about.subject_id) ? about.subject_id : null;
  const task = tasks.some((t) => t.id === about.task_id && t.subject_id === subject) ? about.task_id : null;
  return [{ ...about, subject_id: subject, task_id: task }, save];
}

const RADIUS = 112;
const LENGTH = 2 * Math.PI * RADIUS;

function TimerPanel({ sessions }: { sessions: Session[] }) {
  const { semester, study, timer, go, notify } = useApp();
  const act = useAction();
  const [chosen, setChosen] = useState<Phase>("focus");
  const [about, setAbout] = useChoice();
  const remaining = useRemaining(timer);

  const focusing = timer?.phase === "focus";
  const phase = timer?.phase ?? chosen;
  const planned = timer?.planned ?? (phase === "focus" ? study.focus_minutes : study.break_minutes) * 60;
  const left = timer ? remaining : planned;
  const count = sessions.filter((s) => s.started_at.startsWith(today())).length + 1;

  const describe = (next: About) => {
    setAbout(next);
    if (focusing) api.describeTimer(next).catch((e) => notify(String(e)));
  };
  const start = (next: Phase) => act(() => api.startTimer(next, semester.id, about));
  const stop = () =>
    act(async () => {
      const saved = await api.stopTimer();
      setChosen("focus");
      if (focusing) notify(saved ? tr("Сесію збережено.") : tr("Сесія коротша за 5 хвилин, тож не зберігається."));
    });

  const state =
    timer && !timer.running
      ? tr("На паузі")
      : phase === "break"
        ? tr("Перерва")
        : count <= study.focus_goal
          ? tr("Сесія {0} з {1} сьогодні", count, study.focus_goal)
          : tr("Сесія {0} сьогодні", count);

  return (
    <section className="timer">
      <div className="segmented">
        {(
          [
            ["focus", tr("Фокус · {0} хв", study.focus_minutes)],
            ["break", tr("Перерва · {0} хв", study.break_minutes)],
          ] as const
        ).map(([id, label]) => (
          <button key={id} aria-pressed={id === phase} disabled={!!timer && id !== phase} onClick={() => setChosen(id)}>
            {label}
          </button>
        ))}
      </div>
      <div className="dial" role="timer" aria-label={tr("{0}, лишилося {1}", state, countdown(left))}>
        <svg viewBox="0 0 232 232">
          <circle cx="116" cy="116" r={RADIUS} />
          <circle
            className="dial-left"
            cx="116"
            cy="116"
            r={RADIUS}
            strokeDasharray={LENGTH}
            strokeDashoffset={LENGTH * (1 - left / planned)}
          />
        </svg>
        <div>
          <strong>{countdown(left)}</strong>
          <span className="secondary small">{state}</span>
        </div>
      </div>
      <div className="timer-about">
        {timer && focusing && timer.semester_id !== semester.id ? (
          <p className="secondary center">{tr("{0} · інший семестр", timer.subject ?? tr("Без предмета"))}</p>
        ) : (
          <AboutFields value={about} onChange={describe} />
        )}
        <div className="timer-buttons">
          {!timer && (
            <button className="button primary grow" onClick={() => start(phase)}>
              {phase === "focus" ? tr("Почати") : tr("Почати перерву")}
            </button>
          )}
          {timer && (
            <>
              <button
                className="button primary grow"
                onClick={() => act(timer.running ? api.pauseTimer : api.resumeTimer)}
              >
                {timer.running ? tr("Пауза") : tr("Продовжити")}
              </button>
              <button className="button" onClick={focusing ? stop : () => start("focus")}>
                {focusing ? tr("Завершити") : tr("До фокусу")}
              </button>
            </>
          )}
        </div>
        {!timer && (
          <button className="link small center" onClick={() => go({ screen: "settings", section: "study" })}>
            {tr("Змінити тривалість")}
          </button>
        )}
        {timer && !focusing && (
          <button className="link small center" onClick={stop}>
            {tr("Завершити перерву")}
          </button>
        )}
      </div>
    </section>
  );
}

const total = (sessions: Session[]) => sessions.reduce((sum, s) => sum + s.seconds, 0);

function WeekHours({ sessions }: { sessions: Session[] }) {
  const now = today();
  const start = weekStart(now);
  const days = Array.from({ length: 7 }, (_, i) => {
    const date = addDays(start, i);
    const own = sessions.filter((s) => s.started_at.startsWith(date));
    return { date, count: own.length, seconds: total(own) };
  });
  // Перші хвилини тижня не повинні одразу малювати стовпчик на всю висоту.
  const top = Math.max(3600, ...days.map((d) => d.seconds));
  const sum = days.reduce((all, d) => all + d.seconds, 0);
  return (
    <section>
      <div className="section-title">
        <h2>{tr("Години навчання за тиждень")}</h2>
        <strong>{sum ? duration(sum) : tr("ще немає")}</strong>
      </div>
      <ul className="week-hours">
        {days.map((d) => (
          <li
            key={d.date}
            className={d.date === now ? "today" : undefined}
            title={`${dayMonth(d.date)}: ${d.count ? `${duration(d.seconds)}, ${plural(d.count, "сесія", "сесії", "сесій")}` : tr("сесій не було")}`}
          >
            <span className="small secondary">{d.seconds > 0 && hours(d.seconds)}</span>
            <span className="bar" style={{ height: `${(d.seconds / top) * 120}px` }} />
            <span className="small muted">{weekdayName(d.date)}</span>
          </li>
        ))}
      </ul>
    </section>
  );
}

function LatestGrades() {
  const { grades, subjects, go } = useApp();
  const average = semesterAverage(subjects);
  return (
    <section>
      <div className="section-title">
        <h2>{tr("Останні оцінки та середній бал")}</h2>
        {average !== null && <strong>{tr("Середній: {0}", mark(average))}</strong>}
      </div>
      {grades.length === 0 && <p className="muted">{tr("Оцінок ще немає. Додати їх можна на сторінці предмета.")}</p>}
      <div className="grade-tiles">
        {grades.slice(0, 3).map((g) => (
          <button
            key={g.id}
            className="stat"
            onClick={() => go({ screen: "subjects", subject: g.subject_id, tab: "grades" })}
          >
            <strong className={g.unit === "pass" ? "word" : undefined}>{gradeValue(g)}</strong>
            <span className="ellipsis">{g.title}</span>
            <span className="muted small ellipsis">{subjects.find((s) => s.id === g.subject_id)?.name}</span>
            <span className="muted small">{dayMonth(g.date)}</span>
          </button>
        ))}
      </div>
    </section>
  );
}

function when(session: Session): string {
  const [date, start] = session.started_at.split("T");
  const days = daysBetween(date, today());
  const day = days === 0 ? tr("Сьогодні") : days === 1 ? tr("Вчора") : dayMonth(date);
  return `${day}, ${start.slice(0, 5)} – ${session.ended_at.slice(11, 16)}`;
}

function History({ sessions }: { sessions: Session[] }) {
  const { subjects, tasks } = useApp();
  const [shown, setShown] = useState(PAGE);
  const [editing, setEditing] = useState<Session | null>(null);
  return (
    <section className="history">
      <div className="section-title">
        <h2>{tr("Історія сесій фокусування")}</h2>
        {sessions.length > 0 && <span className="muted small">{tr("за семестр {0}", duration(total(sessions)))}</span>}
      </div>
      {sessions.length === 0 && (
        <p className="muted">{tr("Тут з'являться завершені сесії. Коротші за 5 хвилин не зберігаються.")}</p>
      )}
      <ul className="rows">
        {sessions.slice(0, shown).map((s) => (
          <li key={s.id}>
            <button className="session-row" onClick={() => setEditing(s)}>
              <span className="secondary">{when(s)}</span>
              <strong className="ellipsis">
                {subjects.find((x) => x.id === s.subject_id)?.name ?? <span className="muted">{tr("Без предмета")}</span>}
              </strong>
              <span className="muted ellipsis">
                {[tasks.find((t) => t.id === s.task_id)?.title, s.note].filter(Boolean).join(" · ")}
              </span>
              <span className="session-time">{duration(s.seconds)}</span>
            </button>
          </li>
        ))}
      </ul>
      {sessions.length > shown && (
        <button className="link center" onClick={() => setShown(shown + PAGE * 2)}>
          {tr("Показати ще")}
        </button>
      )}
      {editing && <SessionDialog session={editing} onClose={() => setEditing(null)} />}
    </section>
  );
}

function SessionDialog({ session, onClose }: { session: Session; onClose: () => void }) {
  const { refresh } = useApp();
  const [about, setAbout] = useState<About>({
    subject_id: session.subject_id,
    task_id: session.task_id,
    note: session.note,
  });
  return (
    <FormDialog
      title={tr("Сесія фокусу")}
      subtitle={`${when(session)} · ${duration(session.seconds)}`}
      onClose={onClose}
      onSave={async () => {
        await api.updateSession(session.id, about);
        await refresh();
      }}
      onDelete={async () => {
        await api.deleteSession(session.id);
        await refresh();
      }}
      deleteWarning={tr("Видалити сесію? Її час зникне зі статистики.")}
    >
      <AboutFields value={about} onChange={setAbout} />
    </FormDialog>
  );
}
