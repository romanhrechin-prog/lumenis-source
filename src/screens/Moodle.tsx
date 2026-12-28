/** Підключення навчальної платформи на Moodle і вікно зі змінами з неї. */
import { type ReactNode, useCallback, useEffect, useRef, useState } from "react";
import {
  api,
  type ChangeId,
  type Moodle,
  type Semester,
  type SyncChange,
  type SyncOverview,
  type SyncSubject,
} from "../lib/api";
import { ago, dayMonth, short, today } from "../lib/dates";
import { filesCount, gradeValue, subjectLabel, summaryText, syncText } from "../lib/labels";
import { useAction, useApp } from "../lib/state";
import { Dialog, Field, FormDialog, Segmented } from "../ui";
import { ImportDialog } from "./ImportDialog";
import { driveIdle } from "./Drive";
import { Row } from "./Settings";
import { plural, tr, translate } from "../lib/i18n";

const changesCount = (n: number) => plural(n, "зміну", "зміни", "змін");
const seconds = (moment: string) => new Date(moment).getTime() / 1000;
const moment = (at: string) => {
  const [date, time] = at.split("T");
  return `${dayMonth(date)}, ${time.slice(0, 5)}`;
};

export function MoodleSettings() {
  const { revision, notify, refresh } = useApp();
  const act = useAction();
  const [moodle, setMoodle] = useState<Moodle | null>();
  const [connecting, setConnecting] = useState(false);
  const [syncing, setSyncing] = useState(false);
  useEffect(() => {
    api.moodle().then(setMoodle, (e) => notify(String(e)));
  }, [revision, notify]);

  return (
    <section>
      <h2>{tr("Навчальна платформа")}</h2>
      <ul className="rows">
        {moodle === null && (
          <Row
            title={tr("Синхронізація з Moodle")}
            text={tr(
              "Теми, завдання, терміни, оцінки, матеріали, розклад і посилання на онлайн-заняття приходитимуть з платформи університету (для WSPA це PUW)",
            )}
          >
            <button className="button" onClick={() => setConnecting(true)}>
              {tr("Підключити")}
            </button>
          </Row>
        )}
        {moodle && (
          <>
            <Row
              title={moodle.account.platform || moodle.site}
              text={[
                moodle.account.name,
                moodle.site.replace(/^https?:\/\//, ""),
                moodle.signed_out
                  ? tr("платформа просить увійти знову")
                  : moodle.checked
                    ? tr("звірено {0}", ago(seconds(moodle.checked)))
                    : tr("ще не звірялося"),
              ]
                .filter(Boolean)
                .join(" · ")}
            >
              <button className="button" onClick={() => act(api.disconnectMoodle)}>
                {tr("Відключити")}
              </button>
              {moodle.signed_out ? (
                <button className="button primary" onClick={() => setConnecting(true)}>
                  {tr("Увійти знову")}
                </button>
              ) : (
                <button className="button primary" onClick={() => setSyncing(true)}>
                  {tr("Звірити зараз")}
                </button>
              )}
            </Row>
            <Row
              title={tr("Синхронізувати самостійно")}
              text={
                moodle.confirmed
                  ? tr("Під час запуску й кожні три години, поки Lumenis відкрито")
                  : tr("Почне працювати після того, як ти переглянеш перший список змін")
              }
            >
              <Segmented
                value={moodle.auto ? "on" : "off"}
                options={[
                  ["on", tr("Так")],
                  ["off", tr("Ні")],
                ]}
                onChange={(value) => act(() => api.setMoodleAuto(value === "on"))}
              />
            </Row>
          </>
        )}
      </ul>
      {connecting && (
        <ConnectDialog
          site={moodle?.site}
          onConnected={async () => {
            await refresh();
            setSyncing(true);
          }}
          onClose={() => setConnecting(false)}
        />
      )}
      {syncing && <SyncDialog onClose={() => setSyncing(false)} />}
    </section>
  );
}

function ConnectDialog(props: { site?: string; onConnected: () => Promise<void>; onClose: () => void }) {
  const [site, setSite] = useState(props.site?.replace(/^https:\/\//, "") ?? "puw.wspa.pl");
  const [login, setLogin] = useState("");
  const [password, setPassword] = useState("");
  return (
    <FormDialog
      title={tr("Підключити платформу")}
      subtitle={tr("Дані для входу ті самі, що й на сайті платформи")}
      submit={tr("Підключити")}
      onSave={async () => {
        await api.connectMoodle(site, login, password);
        await props.onConnected();
      }}
      onClose={props.onClose}
    >
      <Field label={tr("Адреса платформи")}>
        <input className="input" value={site} required onChange={(e) => setSite(e.target.value)} />
      </Field>
      <Field label={tr("Логін")}>
        <input
          className="input"
          value={login}
          required
          autoComplete="off"
          spellCheck={false}
          onChange={(e) => setLogin(e.target.value)}
        />
      </Field>
      <Field label={tr("Пароль")}>
        <input
          className="input"
          type="password"
          value={password}
          required
          autoComplete="off"
          onChange={(e) => setPassword(e.target.value)}
        />
      </Field>
      <p className="muted small">
        {tr(
          "Lumenis надсилає пароль лише платформі й не зберігає його. Ключ доступу, який вона видає, лежить у системному сховищі паролів. На платформі Lumenis нічого не змінює.",
        )}
      </p>
    </FormDialog>
  );
}

const id = (subject: number, key: string) => `${subject} ${key}`;
const suggested = (subjects: SyncSubject[]) =>
  subjects.flatMap((s) => s.changes.filter((c) => c.suggested).map((c) => id(s.subject_id, c.key)));

function describe(c: SyncChange): { text: ReactNode; about: string } {
  const files = c.files.length > 0 && filesCount(c.files.length);
  const about = (...parts: (string | false | null)[]) => parts.filter(Boolean).join(" · ");
  switch (c.kind) {
    case "topic":
      return { text: <>{tr("Тема {0}. {1}", c.number, c.title)}</>, about: c.date ? dayMonth(c.date) : tr("без дати") };
    case "rename":
      return { text: <>{tr("Нова назва теми: {0}", c.title)}</>, about: tr("зараз «{0}»", c.place) };
    case "material":
      return { text: <>{tr("Матеріал: {0}", c.title)}</>, about: c.parent ? "" : c.place };
    case "task":
      return {
        text: <>{tr("Завдання: {0}", c.title)}</>,
        about: about(
          !c.parent && c.place,
          files,
          c.due && tr("термін {0}", moment(c.due)),
          c.date
            ? tr("здано {0}", short(c.date))
            : c.due !== null && c.due.slice(0, 10) < today() && tr("термін минув"),
        ),
      };
    case "file":
      return { text: <>{tr("Файл до завдання: {0}", c.title)}</>, about: c.place };
    case "due":
      return { text: <>{tr("Термін: {0}", c.title)}</>, about: moment(c.due!) };
    case "done":
      return { text: <>{tr("Виконано: {0}", c.title)}</>, about: tr("здано {0}", short(c.date!)) };
    case "grade":
      return { text: <>{tr("Оцінка: {0}", c.title)}</>, about: about(gradeValue(c.grade!), dayMonth(c.date!)) };
    case "regrade":
      return { text: <>{tr("Змінена оцінка: {0}", c.title)}</>, about: gradeValue(c.grade!) };
  }
}

const SAVING = tr("Завантажую файли й записую зміни…");

function SyncDialog({ onClose }: { onClose: () => void }) {
  const { semester, subjects, refresh, notify } = useApp();
  const [overview, setOverview] = useState<SyncOverview>();
  const [chosen, setChosen] = useState<Set<string>>(new Set());
  const [schedule, setSchedule] = useState(false);
  const [file, setFile] = useState(0);
  const [importing, setImporting] = useState<{ path: string; specialization: string | null }>();
  const [busy, setBusy] = useState("");
  const [error, setError] = useState("");

  const run = useCallback(async (what: string, action: () => Promise<void>) => {
    setBusy(what);
    setError("");
    try {
      await action();
    } catch (e) {
      setError(String(e));
    }
    setBusy("");
  }, []);

  const check = useCallback(
    (declined = false) =>
      run(tr("Читаю курси на платформі. Це може тривати до хвилини…"), async () => {
        const found = await api.checkMoodle(semester.id, declined);
        setOverview(found);
        setFile(0);
        setChosen(new Set(suggested(found.subjects)));
        setSchedule(!!found.schedule && !found.schedule.risky);
      }),
    [run, semester.id],
  );
  const started = useRef(false);
  useEffect(() => {
    if (started.current) return;
    started.current = true;
    check();
  }, [check]);

  const link = (subject: number, course: number | null) =>
    run(tr("Читаю вибраний курс…"), async () => {
      const found = await api.linkMoodle(subject, course);
      setOverview(found);
      setChosen((old) => {
        const others = [...old].filter((c) => !c.startsWith(`${subject} `));
        return new Set([...others, ...suggested(found.subjects.filter((s) => s.subject_id === subject))]);
      });
    });

  const toggle = (subject: SyncSubject, change: SyncChange) => {
    const next = new Set(chosen);
    const self = id(subject.subject_id, change.key);
    if (next.delete(self)) {
      // Без теми її вміст немає куди записати.
      for (const c of subject.changes) if (c.parent === change.key) next.delete(id(subject.subject_id, c.key));
    } else {
      next.add(self);
      if (change.parent) next.add(id(subject.subject_id, change.parent));
    }
    setChosen(next);
  };

  const apply = () =>
    run(SAVING, async () => {
      const offered: ChangeId[] = overview!.subjects.flatMap((s) =>
        s.changes.map((c) => ({ subject: s.subject_id, key: c.key })),
      );
      const accepted = offered.filter((c) => chosen.has(id(c.subject, c.key)));
      const report = await api.applyMoodle(offered, accepted, schedule);
      await refresh();
      notify(tr("Синхронізовано: {0}", syncText(report) || tr("без змін")));
      onClose();
    });

  const label = (subject: number) => {
    const found = subjects.find((s) => s.id === subject);
    return found ? subjectLabel(found.name, found.kind) : "";
  };
  const changed = overview?.subjects.filter((s) => s.changes.length > 0) ?? [];
  const total = changed.reduce((n, s) => n + s.changes.length, 0) + (overview?.schedule ? 1 : 0);
  const count = chosen.size + (schedule ? 1 : 0);
  // Новий семестр: без розкладу ще немає предметів, які можна було б звіряти.
  const empty = !semester.last_import && subjects.length === 0;
  const unplaced = overview?.subjects.filter((s) => s.unplaced.length > 0) ?? [];

  return (
    <Dialog
      title={empty ? tr("Твій розклад") : tr("Зміни з платформи")}
      subtitle={tr("Семестр «{0}»", semester.name)}
      width={820}
      onClose={() => busy === SAVING || onClose()}
      footer={
        overview && !busy ? (
          <>
            <div className="grow muted small">
              {total > 0 && tr("Те, що без позначки, не запишеться й більше не пропонуватиметься. ")}
              {overview.declined > 0 && (
                <button className="link" onClick={() => check(true)}>
                  {tr("Показати відхилене раніше")}
                </button>
              )}
            </div>
            {empty ? (
              <button className="button" onClick={onClose}>
                {tr("Пізніше")}
              </button>
            ) : (
              <button className="button primary" onClick={apply}>
                {count > 0
                  ? tr("Записати {0}", changesCount(count))
                  : total > 0
                    ? tr("Нічого не записувати")
                    : tr("Готово")}
              </button>
            )}
          </>
        ) : (
          error &&
          !busy && (
            <button className="button primary" onClick={() => check()}>
              {tr("Спробувати знову")}
            </button>
          )
        )
      }
    >
      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
      {busy && (
        <p className="secondary" role="status">
          {busy}
        </p>
      )}
      {overview && !busy && (
        <>
          {empty && overview.schedules.length === 0 && (
            <p className="secondary">
              {tr(
                "Розкладу на платформі не знайшлося. Імпортуй файл .xlsx у Календарі, а потім звір платформу ще раз.",
              )}
            </p>
          )}
          {!empty && total === 0 && <p className="secondary">{tr("Нового на платформі немає.")}</p>}
          <ScheduleBlock
            overview={overview}
            checked={schedule}
            onToggle={() => setSchedule(!schedule)}
            picked={file}
            onPick={setFile}
            onImport={() =>
              run(tr("Завантажую розклад…"), async () => {
                const { course, name } = overview.schedules[file];
                setImporting(await api.moodleSchedule(course, name));
              })
            }
          />
          {changed.map((s) => (
            <section key={s.subject_id} className="sync-subject">
              <h3>{label(s.subject_id)}</h3>
              <ul className="sync-changes">
                {s.changes.map((c) => {
                  const on = chosen.has(id(s.subject_id, c.key));
                  const { text, about } = describe(c);
                  return (
                    <li key={c.key}>
                      <label className={[c.parent && "child", !on && "off"].filter(Boolean).join(" ")}>
                        <input type="checkbox" checked={on} onChange={() => toggle(s, c)} />
                        <span className="grow">
                          {text} <span className="muted small">{about}</span>
                        </span>
                      </label>
                    </li>
                  );
                })}
              </ul>
            </section>
          ))}
          {unplaced.length > 0 && (
            <details>
              <summary className="secondary">
                {tr("Файли, які треба додати вручну: не видно, до якого заняття вони належать")}
              </summary>
              {unplaced.map((s) => (
                <p key={s.subject_id} className="small selectable">
                  {label(s.subject_id)}: <span className="muted">{s.unplaced.join(", ")}</span>
                </p>
              ))}
            </details>
          )}
          {!empty && (
            <details>
              <summary className="secondary">{tr("З яким курсом звіряється кожен предмет")}</summary>
              <div className="sync-links">
                {overview.subjects.map((s) => (
                  <CourseSelect
                    key={s.subject_id}
                    label={label(s.subject_id)}
                    subject={s}
                    overview={overview}
                    onChange={link}
                  />
                ))}
              </div>
            </details>
          )}
        </>
      )}
      {importing && (
        <ImportDialog
          path={importing.path}
          guess={importing.specialization}
          onClose={(imported) => {
            setImporting(undefined);
            if (imported) check();
          }}
        />
      )}
    </Dialog>
  );
}

function CourseSelect(props: {
  label: string;
  subject: SyncSubject;
  overview: SyncOverview;
  onChange: (subject: number, course: number | null) => void;
}) {
  const { subject_id, course_id } = props.subject;
  return (
    <>
      <span>{props.label}</span>
      <select
        className="input"
        aria-label={tr("Курс для «{0}»", props.label)}
        value={course_id ?? ""}
        onChange={(e) => props.onChange(subject_id, e.target.value ? Number(e.target.value) : null)}
      >
        <option value="">{tr("Не синхронізувати")}</option>
        {props.overview.courses.map((c) => (
          <option key={c.id} value={c.id}>
            {c.name}
          </option>
        ))}
      </select>
    </>
  );
}

function ScheduleBlock(props: {
  overview: SyncOverview;
  checked: boolean;
  onToggle: () => void;
  /** Номер вибраного файлу. Він переживає помилку завантаження й закрите вікно імпорту. */
  picked: number;
  onPick: (index: number) => void;
  onImport: () => void;
}) {
  const { schedule, schedules } = props.overview;
  if (schedule?.error) {
    return (
      <p className="notice warning">
        {tr(
          "Розклад «{0}» змінився, але прочитати його не вдалося: {1}",
          schedule.file_name,
          translate(schedule.error),
        )}
      </p>
    );
  }
  if (schedule) {
    return (
      <section className="sync-subject">
        <h3>{tr("Розклад")}</h3>
        <ul className="sync-changes">
          <li>
            <label className={props.checked ? undefined : "off"}>
              <input type="checkbox" checked={props.checked} onChange={props.onToggle} />
              <span className="grow">
                {schedule.file_name} <span className="muted small">{summaryText(schedule.summary)}</span>
                {schedule.risky && (
                  <div className="warning small">
                    {tr("Зникає багато занять. Перевір на платформі, чи це той самий розклад.")}
                  </div>
                )}
              </span>
            </label>
          </li>
        </ul>
      </section>
    );
  }
  if (schedules.length === 0) return null;
  return (
    <section className="sync-subject">
      <h3>{tr("Розклад")}</h3>
      <p className="secondary small">
        {tr(
          "Вибери файл свого напряму й семестру. Далі вкажеш спеціалізацію та підгрупу, а змінами в розкладі Lumenis стежитиме сам.",
        )}
      </p>
      <div className="section-title" style={{ margin: 0, gap: 12 }}>
        <select
          className="input"
          aria-label={tr("Файл розкладу")}
          value={props.picked}
          onChange={(e) => props.onPick(Number(e.target.value))}
        >
          {schedules.map((s, i) => (
            <option key={i} value={i}>
              {s.name}
            </option>
          ))}
        </select>
        <button className="button" onClick={props.onImport}>
          {tr("Імпортувати")}
        </button>
      </div>
    </section>
  );
}

const HOURS = 3;

/** Звіряє платформу під час запуску й кожні кілька годин. */
export function useAutoSync(
  semester: Semester | undefined,
  refresh: () => Promise<void>,
  notify: (message: string) => void,
) {
  const last = useRef({ semester: 0, at: 0, waiting: 0 });
  const target = semester && semester.end_date >= today() ? semester.id : undefined;
  useEffect(() => {
    if (!target) return;
    const sync = async () => {
      const passed = Date.now() - last.current.at;
      if (last.current.semester === target && passed < HOURS * 3_600_000) return;
      // Відкрите вікно може саме показувати ці дані.
      if (document.querySelector("dialog[open]")) return;
      const before = last.current.waiting;
      last.current = { semester: target, at: Date.now(), waiting: before };
      // Спершу отримуємо зміни з іншого комп'ютера, щоб не переносити з платформи те саме вдруге.
      await driveIdle();
      const done = await api.autoMoodle(target);
      if (!done) return;
      last.current.waiting = done.waiting;
      await refresh();
      const news = syncText(done.report);
      const waiting =
        done.waiting > before && tr("{0} переглянь у Налаштуваннях → «Звірити зараз»", changesCount(done.waiting));
      if (news || waiting) notify([news && tr("З платформи: {0}", news), waiting].filter(Boolean).join(". "));
    };
    const attempt = () =>
      sync().catch((e) => {
        if (!String(e).startsWith(tr("Платформа не відповідає"))) return notify(tr("Синхронізація: {0}", e));
        // Без інтернету мовчимо й пробуємо за десять хвилин: Wi-Fi міг ще не під'єднатися.
        last.current.at = Date.now() - HOURS * 3_600_000 + 600_000;
      });
    const first = window.setTimeout(attempt, 3000);
    // Щохвилини, бо під час сну комп'ютера довгий таймер стоїть.
    const timer = window.setInterval(attempt, 60_000);
    return () => {
      clearTimeout(first);
      clearInterval(timer);
    };
  }, [target, refresh, notify]);
}
