import { BookOpen, Calendar, Clock, FileText, LayoutGrid, Search } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, type AppInfo, type Grade, type Reminder, type Semester, type Study, type Subject, type Task } from "./lib/api";
import { useFileDrop } from "./lib/drop";
import { previewType, type Preview } from "./lib/files";
import { withoutExtension } from "./lib/labels";
import { savePages } from "./lib/page";
import { saveSettings, settings } from "./lib/settings";
import { useNavigation } from "./lib/navigation";
import { AppContext, type AppState, type Route, type Screen } from "./lib/state";
import { countdown, type TimerState, useRemaining } from "./lib/timer";
import { useRestore } from "./screens/Backup";
import { CalendarScreen } from "./screens/Calendar";
import { DriveStart, useDrive } from "./screens/Drive";
import { FocusScreen } from "./screens/Focus";
import { Home } from "./screens/Home";
import { useAutoSync } from "./screens/Moodle";
import { NotesScreen } from "./screens/Notes";
import { SearchDialog } from "./screens/Search";
import { SemesterDialog } from "./screens/SemesterDialog";
import { SemesterSwitcher } from "./screens/SemesterSwitcher";
import { SettingsScreen } from "./screens/Settings";
import { SubjectPage } from "./screens/SubjectPage";
import { Subjects } from "./screens/Subjects";
import { UpdateButton, useUpdates } from "./screens/Update";
import { Viewer } from "./screens/Viewer";
import { Empty, Segmented } from "./ui";
import { TitleBar } from "./ui/TitleBar";
import { useLeave } from "./lib/motion";
import { LANGUAGES, tr } from "./lib/i18n";
import { changeLanguage } from "./lib/language";

const NAV: [Screen, string, typeof Calendar][] = [
  ["home", tr("Головна"), LayoutGrid],
  ["subjects", tr("Предмети"), BookOpen],
  ["calendar", tr("Календар"), Calendar],
  ["notes", tr("Нотатки"), FileText],
  ["focus", tr("Фокус"), Clock],
];

/** Як часто перечитуються дзвіник і таймер. */
const PAUSE = 20_000;

export function App() {
  const [info, setInfo] = useState<AppInfo | null>(null);
  const [searching, setSearching] = useState(false);
  const [settingsStep, setSettingsStep] = useState(0);
  const [semesters, setSemesters] = useState<Semester[] | null>(null);
  const [subjects, setSubjects] = useState<Subject[]>([]);
  const [tasks, setTasks] = useState<Task[]>([]);
  const [grades, setGrades] = useState<Grade[]>([]);
  const [study, setStudy] = useState<Study | null>(null);
  const [reminders, setReminders] = useState<Reminder[]>([]);
  const [timer, setTimer] = useState<TimerState | null>(null);
  const [preview, setPreview] = useState<Preview | null>(null);
  const [background, setBackground] = useState(false);
  const [revision, setRevision] = useState(0);
  const [toast, setToast] = useState("");
  const [creating, setCreating] = useState(false);
  const toastTimer = useRef(0);

  const notify = useCallback((message: string) => {
    setToast(message);
    clearTimeout(toastTimer.current);
    toastTimer.current = window.setTimeout(() => setToast(""), 7000);
  }, []);

  const restore = useRestore(notify);

  const readTimer = useCallback(async () => {
    const next = await api.timer();
    setTimer(next && { ...next, at: performance.now() });
  }, []);

  const refresh = useCallback(async () => {
    try {
      const all = await api.semesters();
      const active = all.find((s) => s.active);
      const [found, todo, marks] = active
        ? await Promise.all([api.subjects(active.id), api.tasks(active.id), api.grades(active.id)])
        : [[], [], []];
      setStudy(await api.study());
      setReminders(await api.reminders());
      await readTimer();
      setBackground(await api.backgroundEnabled());
      setSubjects(found);
      setTasks(todo);
      setGrades(marks);
      setSemesters(all);
      setRevision((r) => r + 1);
    } catch (e) {
      notify(String(e));
    }
  }, [notify, readTimer]);

  useEffect(() => {
    api.setLanguage(settings.language).catch((e) => notify(String(e)));
    api.appInfo().then(setInfo, (e) => notify(String(e)));
    refresh();
  }, [refresh, notify]);

  useEffect(() => {
    const reread = () => {
      api.reminders().then(setReminders, () => {});
      readTimer().catch(() => {});
    };
    const interval = window.setInterval(reread, PAUSE);
    // У згорнутому вікні й під час сну комп'ютера відлік на екрані відстає.
    document.addEventListener("visibilitychange", reread);
    window.addEventListener("focus", reread);
    // Скінчився фокус або перерва.
    const listening = listen("timer", refresh);
    return () => {
      clearInterval(interval);
      document.removeEventListener("visibilitychange", reread);
      window.removeEventListener("focus", reread);
      listening.then((stop) => stop());
    };
  }, [readTimer, refresh]);

  const active = semesters?.find((s) => s.active)?.id;
  const activate = useCallback(
    async (target: number) => {
      await savePages();
      await api.activateSemester(target);
      await refresh();
    },
    [refresh],
  );
  const { route, step, go, remember } = useNavigation({ active, semesters, subjects, activate, notify });
  const visit = useCallback(
    async (target: number, to: Route) => {
      if (target !== active) await activate(target);
      go(to);
    },
    [active, activate, go],
  );
  // Клік на системному сповіщенні відкриває завдання, зокрема й під час запуску.
  useEffect(() => {
    if (!active) return;
    const open = async () => {
      const task = await api.openedTask();
      if (!task) return;
      // Перехід закрив би вікно разом із незбереженим.
      if (document.querySelector("dialog[open]")) {
        return notify(tr("Закрий відкрите вікно й вибери завдання під дзвіником."));
      }
      const { semester_id, subject_id, task_id } = task;
      await visit(semester_id, { screen: "subjects", subject: subject_id, task: task_id });
    };
    const attempt = () => open().catch((e) => notify(String(e)));
    attempt();
    const listening = listen("open-task", attempt);
    return () => void listening.then((stop) => stop());
  }, [active, visit, notify]);

  const openFile = useCallback<AppState["openFile"]>(
    async (file, { name, url, missing }, place) => {
      // У нотатках швидкий перегляд відкривається для будь-якого файлу.
      if (!url && !missing && (previewType(name) || file.kind === "note")) return setPreview({ file, name, place });
      try {
        await (url ? api.openUrl(url) : api.openFile(file));
      } catch (e) {
        notify(String(e));
        // Файл могли прибрати з папки: позначка про це з'явиться в списку.
        await refresh();
      }
    },
    [notify, refresh],
  );
  const openSearch = useCallback(() => setSearching(true), []);
  const changeSettings = useCallback((change: Parameters<typeof saveSettings>[0]) => {
    saveSettings(change);
    setSettingsStep((n) => n + 1);
  }, []);

  useEffect(() => {
    const press = (e: KeyboardEvent) => {
      // code, а не key: в українській розкладці на цій клавіші «л».
      if (!(e.ctrlKey || e.metaKey) || e.shiftKey || e.altKey || e.code !== "KeyK") return;
      e.preventDefault();
      if (!document.querySelector("dialog[open]")) setSearching(true);
    };
    document.addEventListener("keydown", press);
    return () => document.removeEventListener("keydown", press);
  }, []);

  // Рядок завдання приймає файли з умовою на будь-якому екрані, а місце поруч із рядками робить із них нове завдання.
  useFileDrop(async (zone, paths) => {
    const task = /^task:(\d+)$/.exec(zone);
    const fresh = /^new-task:(\d+):(\d*)$/.exec(zone);
    if (!task && !fresh) return;
    try {
      if (task) await api.addTaskFiles(Number(task[1]), paths);
      else if (fresh) {
        const title = await taskFromFiles(Number(fresh[1]), fresh[2] ? Number(fresh[2]) : null, paths);
        notify(tr("Створено завдання «{0}». Натисни на нього, щоб додати термін.", title));
      }
    } catch (e) {
      notify(String(e));
    }
    await refresh();
  });

  const { update, check, open: openUpdate, dialog: updateDialog } = useUpdates(info, notify);
  const updates = useMemo(() => ({ update, check, open: openUpdate }), [update, check, openUpdate]);
  const semester = semesters?.find((s) => s.active);
  const drive = useDrive(revision, refresh, notify);
  useAutoSync(semester, refresh, notify);
  const state = useMemo(
    () =>
      semester && semesters && info && study
        ? {
            info, semester, semesters, subjects, tasks, grades, study, reminders, background, timer,
            revision, refresh, go, remember, visit, openSearch, updates, drive, changeSettings, notify, openFile,
          }
        : null,
    // settingsStep: після зміни налаштувань екрани мають перемалюватися.
    [
      info, semester, semesters, subjects, tasks, grades, study, reminders, background, timer,
      revision, refresh, go, remember, visit, openSearch, updates, drive, changeSettings, notify, openFile, settingsStep,
    ],
  );

  const message = toast && <Toast key={toast} text={toast} />;

  if (!semesters || !info || !study) {
    return (
      <>
        <TitleBar />
        {message}
      </>
    );
  }
  if (!state) {
    return (
      <div className="content">
        <TitleBar />
        <div className="page">
          <Empty
            title={tr("Почнімо із семестру")}
            text={tr("Семестр — це окремий простір зі своїми предметами й розкладом. Створи перший, а потім імпортуй у нього розклад.")}
          >
            <button className="button primary" onClick={() => setCreating(true)}>
              {tr("Створити семестр")}
            </button>
            <button className="button" onClick={restore.choose}>
              {tr("Відновити з копії")}
            </button>
            <DriveStart drive={drive} />
            {update && <UpdateButton update={update} onClick={openUpdate} />}
            <Segmented
              value={settings.language}
              options={LANGUAGES}
              onChange={(language) => changeLanguage(language, "home").catch((e) => notify(String(e)))}
            />
          </Empty>
          {creating && <SemesterDialog onSaved={refresh} onClose={() => setCreating(false)} />}
          {restore.dialog}
          {updateDialog}
          {drive.dialog}
          {message}
        </div>
      </div>
    );
  }

  const { screen } = route;
  const subject = subjects.find((s) => s.id === route.subject);
  return (
    <AppContext.Provider value={state}>
      <div className="app">
        <aside className="sidebar" data-tauri-drag-region>
          <SemesterSwitcher screen={screen} />
          <button className="search-button" title={tr("Пошук")} onClick={openSearch}>
            <Search size={16} />
            <span className="grow label">{tr("Пошук…")}</span>
            <kbd>Ctrl</kbd>
            <kbd>K</kbd>
          </button>
          <nav className="nav">
            {NAV.map(([id, label, Icon]) => (
              <button key={id} aria-label={label} title={label} aria-current={screen === id ? "page" : undefined} onClick={() => go(id)}>
                <Icon size={18} strokeWidth={1.8} />
                <span className="label">{label}</span>
                {id === "focus" && timer && <NavTimer timer={timer} />}
              </button>
            ))}
          </nav>
          {update && <UpdateButton update={update} onClick={openUpdate} />}
        </aside>
        <div className="content">
          <TitleBar color={screen === "subjects" ? subject?.color : undefined} />
          {/* key: інший семестр починає екран із чистого стану */}
          <main key={state.semester.id} style={{ minHeight: 0 }}>
            {screen === "home" && <Home />}
            {screen === "subjects" &&
              (subject ? (
                <SubjectPage key={subject.id} subject={subject} route={route} />
              ) : (
                <Subjects />
              ))}
            {screen === "calendar" && <CalendarScreen key={step} date={route.date} event={route.event} />}
            {screen === "settings" && <SettingsScreen section={route.section} />}
            {screen === "notes" && <NotesScreen note={route.note} />}
            {screen === "focus" && <FocusScreen />}
          </main>
        </div>
      </div>
      {preview && <Viewer preview={preview} onClose={() => setPreview(null)} />}
      {searching && <SearchDialog onClose={() => setSearching(false)} />}
      {updateDialog}
      {drive.dialog}
      {message}
    </AppContext.Provider>
  );
}

/** Одне завдання з усіма файлами; називається як перший із них. */
async function taskFromFiles(subject: number, topic: number | null, paths: string[]): Promise<string> {
  const title = withoutExtension(paths[0].split("/").pop()!);
  const id = await api.createTask(subject, {
    topic_id: topic,
    title,
    description: "",
    due_date: null,
    due_time: null,
    status: "todo",
    priority: 1,
    remind_hours: null,
    subtasks: [],
  });
  await api.addTaskFiles(id, paths);
  return title;
}

function Toast({ text }: { text: string }) {
  const ref = useRef<HTMLDivElement>(null);
  useLeave(ref, { opacity: 0, translate: "0 8px" });
  return (
    <div ref={ref} className="toast" role="status">
      {text}
    </div>
  );
}

/** Скільки лишилося, видно з будь-якого екрана. */
function NavTimer({ timer }: { timer: TimerState }) {
  const left = useRemaining(timer);
  return (
    <span className={timer.running ? "nav-timer" : "nav-timer paused"} title={timer.phase === "focus" ? tr("Фокус") : tr("Перерва")}>
      {countdown(left)}
    </span>
  );
}
