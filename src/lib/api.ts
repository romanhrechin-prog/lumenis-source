import { invoke as call, type InvokeArgs } from "@tauri-apps/api/core";
import { translate } from "./i18n";
import type { Language } from "./settings";

/** Помилки приходять готовим українським текстом. */
const invoke = <T>(command: string, args?: InvokeArgs): Promise<T> =>
  call<T>(command, args).catch((e) => {
    throw translate(String(e));
  });

export type Kind = "lecture" | "lab" | "exercise" | "workshop" | "language" | "other" | "own";

export interface Semester {
  id: number;
  name: string;
  program: string;
  start_date: string;
  end_date: string;
  active: boolean;
  last_import: string | null;
  import_profile: Profile | null;
}
export type SemesterInput = Pick<Semester, "name" | "program" | "start_date" | "end_date">;

export interface Subject {
  id: number;
  name: string;
  kind: Kind;
  teacher: string;
  color: number;
  url: string;
  /** Посилання на онлайн-заняття. */
  meeting_url: string;
  pinned: boolean;
  event_count: number;
  topics: number;
  topics_done: number;
  /** Середня оцінка у шкалі 2–5. */
  average: number | null;
  /** Остання зміна предмета чи чогось у ньому, секунди Unix. */
  updated_at: number;
}
export type SubjectInput = Pick<Subject, "name" | "kind" | "teacher" | "url" | "meeting_url" | "pinned"> & {
  color: number | null;
};

export interface CalendarEvent {
  id: number;
  subject_id: number | null;
  title: string;
  kind: Kind;
  color: number | null;
  date: string;
  start: string;
  end: string;
  room: string;
  online: boolean;
  teacher: string;
  note: string;
  usual_time: string | null;
  shared_with: string[];
  imported: boolean;
  edited: boolean;
  /** Куди заходити на онлайн-заняття: перша кімната найімовірніша. */
  rooms: Room[];
  /** Предмет звіряється з курсом платформи, тож кімната може ще з'явитися. */
  synced: boolean;
}
export interface Room {
  /** Порожньо для посилання, яке користувач додав до предмета сам. */
  name: string;
  url: string;
  /** Кімната саме для цього дня, а не стала. */
  dated: boolean;
}
export type EventInput = Omit<
  CalendarEvent,
  "id" | "color" | "usual_time" | "shared_with" | "imported" | "edited" | "rooms" | "synced"
>;

export interface Topic {
  id: number;
  subject_id: number;
  number: number;
  title: string;
  /** День заняття, на якому була тема. */
  date: string | null;
  done: boolean;
  /** Ім'я папки й файлу .md без розширення. */
  folder: string;
  /** Остання зміна, секунди Unix. */
  updated_at: number;
  materials: number;
  works: number;
}
export interface TopicInput {
  number: number | null;
  title: string;
  date: string | null;
}

/** Файл або посилання: матеріал теми, виконана робота чи умова завдання. */
export interface Attachment {
  id: number;
  name: string;
  /** Заповнено лише для посилань. */
  url: string | null;
  size: number;
  added_on: string;
  /** Файл прибрали з папки поза застосунком. */
  missing: boolean;
}

export type Role = "material" | "work";
export interface TopicFile extends Attachment {
  role: Role;
  task_id: number | null;
}

/** Пункт чекліста; у нового ще немає id. */
export interface Subtask {
  id: number | null;
  title: string;
  done: boolean;
}

export type Status = "todo" | "doing" | "done";
export interface Task {
  id: number;
  subject_id: number;
  topic_id: number | null;
  title: string;
  description: string;
  due_date: string | null;
  due_time: string | null;
  status: Status;
  priority: number;
  completed_on: string | null;
  /** За скільки годин нагадати: null — як у Налаштуваннях, 0 — не нагадувати. */
  remind_hours: number | null;
  subtasks: Subtask[];
  /** Умова завдання від викладача. */
  files: Attachment[];
}
export type TaskInput = Omit<Task, "id" | "subject_id" | "completed_on" | "files">;

/** scale — шкала 2–5; pass — без числа: 1 — «Pozytywna», 0 — «Negatywna». */
export type Unit = "scale" | "percent" | "pass";
export interface Grade {
  id: number;
  subject_id: number;
  task_id: number | null;
  title: string;
  unit: Unit;
  value: number;
  /** Те саме у шкалі 2–5; `null` — оцінка без числа, у середній бал не входить. */
  mark: number | null;
  date: string;
}
export type GradeInput = Pick<Grade, "task_id" | "title" | "unit" | "value" | "date">;

/** Над чим працюють під час сесії фокусу. */
export interface About {
  subject_id: number | null;
  task_id: number | null;
  note: string;
}
export type Phase = "focus" | "break";
export interface Timer extends About {
  phase: Phase;
  /** Секунди. */
  planned: number;
  elapsed: number;
  running: boolean;
  semester_id: number;
  /** Назва предмета: він може бути з іншого семестру. */
  subject: string | null;
}
export interface Session extends About {
  id: number;
  /** «РРРР-ММ-ДДTГГ:ХХ:СС» */
  started_at: string;
  ended_at: string;
  /** Час роботи без пауз. */
  seconds: number;
}

/** Що зроблено за день: для графіка активності. */
export interface ActiveDay {
  date: string;
  sessions: number;
  seconds: number;
  tasks: number;
  pages: number;
  works: number;
}

/** Де взяти файл: у темі, в умові завдання чи серед вкладень нотаток. */
export type FileRef = { kind: "topic" | "task"; id: number } | { kind: "note"; name: string };

/** Звідки файл предмета; `note` — вкладення нотатки або сторінки теми. */
export type FileSource = Role | "task" | "note";
export interface SubjectFile extends Omit<Attachment, "id" | "added_on"> {
  source: FileSource;
  /** `null` — вкладення: його знаходять за іменем. */
  id: number | null;
  topic_id: number | null;
  /** Назва теми, завдання або нотатки. */
  place: string;
}

export type ShareWay = "telegram" | "phone" | "bluetooth" | "mail" | "copy" | "folder";
/** Програми, знайдені на цьому комп'ютері. */
export type ShareWays = Record<"telegram" | "phone" | "bluetooth" | "mail", boolean>;

/** Налаштування навчання, спільні для вікна й фонових нагадувань. */
export interface Study {
  /** 0 — не нагадувати. */
  remind_hours: number;
  /** Від скількох відсотків ставиться 3; 3,5; 4; 4,5; 5. */
  scale: number[];
  focus_minutes: number;
  break_minutes: number;
  /** Скільки сесій хочеться зробити за день. */
  focus_goal: number;
}

/** Рядок під дзвіником. */
export interface Reminder {
  task_id: number;
  subject_id: number;
  semester_id: number;
  title: string;
  subject: string;
  subject_kind: Kind;
  color: number;
  due_date: string;
  due_time: string | null;
  overdue: boolean;
  unread: boolean;
}

/** Предмет, до якого належить запис, навіть якщо він з іншого семестру. */
interface Owner {
  semester_id: number;
  subject_id: number | null;
  subject: string | null;
  subject_kind: Kind | null;
}

export interface Note extends Owner {
  id: number;
  title: string;
  /** Ім'я файлу без .md. */
  file: string;
  tags: string[];
  excerpt: string;
  updated_at: number;
  missing: boolean;
}
export type NoteInput = Pick<Note, "title" | "subject_id" | "tags">;

/** Сторінка, на яку можна послатися через `[[…]]`: нотатка або тема. */
export interface LinkTarget extends Owner {
  note_id: number | null;
  topic_id: number | null;
  file: string;
  title: string;
}

export type HitKind = "subject" | "topic" | "task" | "note" | "event";
export interface Hit extends Owner {
  kind: HitKind;
  id: number;
  title: string;
  excerpt: string;
  date: string | null;
  color: number | null;
}

export interface PageSave {
  text: string;
  /** Файл тим часом змінила інша програма. */
  replaced: boolean;
}

export interface AppInfo {
  version: string;
  data_dir: string;
  data_dir_fixed: boolean;
  /** Чи вміє ця збірка оновлюватися сама: запущена з коду — ні. */
  updates: boolean;
}

export interface Update {
  version: string;
  /** Що змінилося, рядками «- …». */
  notes: string;
}

/** Що лежить у резервній копії. */
export interface Backup {
  /** «РРРР-ММ-ДДTГГ:ХХ:СС» */
  created: string | null;
  semesters: string[];
  subjects: number;
  topics: number;
  tasks: number;
  notes: number;
}

export interface Profile {
  specialization: string;
  subgroups: Record<string, string>;
}
export interface ImportRequest {
  path: string;
  profile: Profile | null;
  skipped: string[];
}
export interface ImportSummary {
  added: number;
  updated: number;
  removed: number;
  unchanged: number;
  kept: number;
}
export interface PreviewCourse {
  key: string;
  name: string;
  kind: Kind;
  teacher: string;
  subgroup: string | null;
  shared_with: string[];
  exceptions: string[];
  notes: string[];
  lessons: { date: string; online: boolean }[];
  exists: boolean;
}
export interface ImportPreview {
  file_name: string;
  sheet: string;
  title: string;
  specializations: { id: string; label: string }[];
  profile: Profile;
  subgroups: { subject: string; name: string; options: string[] }[];
  courses: PreviewCourse[];
  warnings: { cell: string; text: string }[];
  extras: string[];
  first_date: string | null;
  last_date: string | null;
  outside_semester: number;
  summary: ImportSummary;
}

/** Синхронізація між комп'ютерами. */
export interface DriveStatus {
  /** Чи є в цій збірці вхід через Google. */
  available: boolean;
  /** `null` — вимкнено. */
  email: string | null;
  signed_out: boolean;
  /** Коли дані востаннє збігалися з Drive, секунди Unix. */
  synced: number | null;
}
export type DataContents = Omit<Backup, "created">;
export interface DriveConflict {
  version: string;
  /** Комп'ютер, з якого відправлено версію на Drive. */
  device: string;
  saved_at: number;
  drive: DataContents;
  here: DataContents;
  /** Дані цього комп'ютера ще не синхронізувалися. */
  first: boolean;
}
export interface DriveChoice {
  side: "here" | "drive";
  version: string;
}
export type DriveReport =
  | { kind: "skipped" | "offline" }
  | { kind: "done"; received: boolean; copy: string | null }
  | { kind: "conflict"; conflict: DriveConflict };

/** Підключена навчальна платформа. */
export interface Moodle {
  site: string;
  account: { name: string; platform: string };
  auto: boolean;
  /** Перший список змін користувач уже переглянув. */
  confirmed: boolean;
  /** «РРРР-ММ-ДДTГГ:ХХ:СС» */
  checked: string | null;
  signed_out: boolean;
}
export interface SyncChange {
  key: string;
  kind: "topic" | "rename" | "material" | "task" | "file" | "due" | "done" | "grade" | "regrade";
  title: string;
  /** Тема або завдання, до яких це належить. */
  place: string;
  number: number | null;
  date: string | null;
  due: string | null;
  grade: Pick<Grade, "unit" | "value"> | null;
  files: string[];
  /** Нова тема, без якої цю зміну немає куди записати. */
  parent: string | null;
  suggested: boolean;
}
export interface SyncSubject {
  subject_id: number;
  course_id: number | null;
  changes: SyncChange[];
  unplaced: string[];
}
export interface SyncOverview {
  courses: { id: number; name: string }[];
  subjects: SyncSubject[];
  schedule: { file_name: string; summary: ImportSummary; risky: boolean; error: string | null } | null;
  /** Файли, з яких вибрати свій розклад, якщо він ще невідомий. */
  schedules: { course: number; name: string }[];
  declined: number;
}
export interface ChangeId {
  subject: number;
  key: string;
}
export interface SyncReport {
  topics: number;
  tasks: number;
  files: number;
  due: number;
  done: number;
  grades: number;
  schedule: ImportSummary | null;
  failed: string[];
}

export const api = {
  appInfo: () => invoke<AppInfo>("app_info"),
  setLanguage: (code: Language) => invoke("set_language", { code }),
  moveData: (target: string) => invoke("move_data", { target }),
  exportData: (target: string) => invoke<Backup>("export_data", { target }),
  inspectBackup: (path: string) => invoke<Backup>("inspect_backup", { path }),
  /** Якщо все вдалося, застосунок перезапускається. */
  restoreData: (path: string) => invoke("restore_data", { path }),
  openDataFolder: () => invoke("open_data_folder"),
  search: (query: string) => invoke<Hit[]>("search", { query }),

  semesters: () => invoke<Semester[]>("semesters"),
  createSemester: (input: SemesterInput) => invoke<number>("create_semester", { input }),
  updateSemester: (id: number, input: SemesterInput) => invoke("update_semester", { id, input }),
  activateSemester: (id: number) => invoke("activate_semester", { id }),
  deleteSemester: (id: number) => invoke("delete_semester", { id }),

  subjects: (semester: number) => invoke<Subject[]>("subjects", { semester }),
  createSubject: (semester: number, input: SubjectInput) =>
    invoke<number>("create_subject", { semester, input }),
  updateSubject: (id: number, input: SubjectInput) => invoke("update_subject", { id, input }),
  pinSubject: (id: number, pinned: boolean) => invoke("pin_subject", { id, pinned }),
  /** Порядок плиток, який користувач розставив сам. */
  orderSubjects: (ids: number[]) => invoke("order_subjects", { ids }),
  deleteSubject: (id: number) => invoke("delete_subject", { id }),

  topics: (subject: number) => invoke<Topic[]>("topics", { subject }),
  createTopic: (subject: number, input: TopicInput) => invoke<number>("create_topic", { subject, input }),
  updateTopic: (id: number, input: TopicInput) => invoke("update_topic", { id, input }),
  setTopicDone: (id: number, done: boolean) => invoke("set_topic_done", { id, done }),
  deleteTopic: (id: number) => invoke("delete_topic", { id }),
  openTopicFolder: (id: number) => invoke("open_topic_folder", { id }),

  page: (topic: number) => invoke<string>("page", { topic }),
  savePage: (topic: number, text: string, base: string) =>
    invoke<PageSave>("save_page", { topic, text, base }),
  template: () => invoke<string>("template"),
  saveTemplate: (text: string) => invoke("save_template", { text }),

  topicFiles: (topic: number) => invoke<TopicFile[]>("topic_files", { topic }),
  addFiles: (topic: number, role: Role, paths: string[], task: number | null = null) =>
    invoke("add_files", { topic, role, task, paths }),
  addLink: (topic: number, url: string, name: string) => invoke("add_link", { topic, url, name }),
  setFileTask: (id: number, task: number | null) => invoke("set_file_task", { id, task }),
  deleteFile: (id: number) => invoke("delete_file", { id }),
  openFile: (file: FileRef) => invoke("open_file", { file }),
  /** Документи й презентації приходять уже як PDF. */
  readFile: (file: FileRef) => invoke<ArrayBuffer>("read_file", { file }),
  saveFile: (file: FileRef, target: string) => invoke("save_file", { file, target }),
  subjectFiles: (subject: number) => invoke<SubjectFile[]>("subject_files", { subject }),
  saveSubjectFiles: (subject: number, target: string) =>
    invoke<{ folder: string; copied: number; missing: number }>("save_subject_files", { subject, target }),
  shareWays: () => invoke<ShareWays>("share_ways"),
  shareFiles: (files: FileRef[], way: ShareWay) => invoke("share_files", { files, way }),
  openUrl: (url: string) => invoke("open_url", { url }),

  tasks: (semester: number) => invoke<Task[]>("tasks", { semester }),
  createTask: (subject: number, input: TaskInput) => invoke<number>("create_task", { subject, input }),
  updateTask: (id: number, input: TaskInput) => invoke("update_task", { id, input }),
  setTaskDone: (id: number, done: boolean) => invoke("set_task_done", { id, done }),
  setSubtaskDone: (id: number, done: boolean) => invoke("set_subtask_done", { id, done }),
  deleteTask: (id: number) => invoke("delete_task", { id }),
  addTaskFiles: (task: number, paths: string[]) => invoke("add_task_files", { task, paths }),
  addTaskLink: (task: number, url: string, name: string) => invoke("add_task_link", { task, url, name }),
  deleteTaskFile: (id: number) => invoke("delete_task_file", { id }),

  grades: (semester: number) => invoke<Grade[]>("grades", { semester }),
  createGrade: (subject: number, input: GradeInput) => invoke<number>("create_grade", { subject, input }),
  updateGrade: (id: number, input: GradeInput) => invoke("update_grade", { id, input }),
  deleteGrade: (id: number) => invoke("delete_grade", { id }),
  study: () => invoke<Study>("study"),
  saveStudy: (study: Study) => invoke("save_study", { study }),

  timer: () => invoke<Timer | null>("timer"),
  startTimer: (phase: Phase, semester: number, about: About) => invoke("start_timer", { phase, semester, about }),
  pauseTimer: () => invoke("pause_timer"),
  resumeTimer: () => invoke("resume_timer"),
  describeTimer: (about: About) => invoke("describe_timer", { about }),
  stopTimer: () => invoke<boolean>("stop_timer"),
  sessions: (semester: number) => invoke<Session[]>("sessions", { semester }),
  updateSession: (id: number, about: About) => invoke("update_session", { id, about }),
  deleteSession: (id: number) => invoke("delete_session", { id }),

  activity: (from: string, to: string) => invoke<ActiveDay[]>("activity", { from, to }),

  reminders: () => invoke<Reminder[]>("reminders"),
  markRemindersSeen: () => invoke("mark_reminders_seen"),
  remindTime: (date: string, time: string | null, hours: number) =>
    invoke<{ at: string; passed: boolean }>("remind_time", { date, time, hours }),
  backgroundEnabled: () => invoke<boolean>("background_enabled"),
  setBackground: (enabled: boolean) => invoke("set_background", { enabled }),
  openedTask: () =>
    invoke<{ semester_id: number; subject_id: number; task_id: number } | null>("opened_task"),

  notes: (query = "") => invoke<Note[]>("notes", { query }),
  createNote: (semester: number, input: NoteInput, text = "") =>
    invoke<number>("create_note", { semester, input, text }),
  updateNote: (id: number, input: NoteInput) => invoke("update_note", { id, input }),
  deleteNote: (id: number) => invoke("delete_note", { id }),
  noteText: (id: number) => invoke<string>("note_text", { id }),
  saveNote: (id: number, text: string, base: string) => invoke<PageSave>("save_note", { id, text, base }),
  attach: (paths: string[]) => invoke<string[]>("attach", { paths }),
  linkTargets: () => invoke<LinkTarget[]>("link_targets"),

  events: (semester: number, from: string, to: string) =>
    invoke<CalendarEvent[]>("events", { semester, from, to }),
  createEvent: (semester: number, input: EventInput) =>
    invoke<number>("create_event", { semester, input }),
  updateEvent: (id: number, input: EventInput) => invoke("update_event", { id, input }),
  deleteEvent: (id: number) => invoke("delete_event", { id }),

  previewImport: (semester: number, request: ImportRequest) =>
    invoke<ImportPreview>("preview_import", { semester, request }),
  applyImport: (semester: number, request: ImportRequest, createSubjects: boolean) =>
    invoke<ImportSummary>("apply_import", { semester, request, createSubjects }),

  checkUpdate: (beta: boolean) => invoke<Update | null>("check_update", { beta }),
  /** Повертається лише з помилкою: після встановлення Lumenis перезапускається. */
  installUpdate: () => invoke("install_update"),

  driveStatus: () => invoke<DriveStatus>("drive_status"),
  /** Триває, доки користувач не ввійде у браузері. */
  connectDrive: () => invoke("drive_connect"),
  cancelDrive: () => invoke("drive_cancel"),
  disconnectDrive: () => invoke("drive_disconnect"),
  syncDrive: (choice: DriveChoice | null, thorough: boolean) => invoke<DriveReport>("drive_sync", { choice, thorough }),

  moodle: () => invoke<Moodle | null>("moodle_status"),
  connectMoodle: (site: string, login: string, password: string) =>
    invoke("moodle_connect", { site, login, password }),
  disconnectMoodle: () => invoke("moodle_disconnect"),
  setMoodleAuto: (auto: boolean) => invoke("moodle_set_auto", { auto }),
  /** `declined` — показати й те, від чого раніше відмовилися. */
  checkMoodle: (semester: number, declined: boolean) => invoke<SyncOverview>("moodle_check", { semester, declined }),
  linkMoodle: (subject: number, course: number | null) =>
    invoke<SyncOverview>("moodle_link", { subject, course }),
  /** Завантажує розклад. `specialization` — на яку вказують назви курсів, якщо це зрозуміло. */
  moodleSchedule: (course: number, name: string) =>
    invoke<{ path: string; specialization: string | null }>("moodle_schedule", { course, name }),
  /** Перечитує курс і каже, куди заходити на заняття просто зараз. */
  moodleRoom: (event: number) => invoke<Room | null>("moodle_room", { event }),
  applyMoodle: (offered: ChangeId[], accepted: ChangeId[], schedule: boolean) =>
    invoke<SyncReport>("moodle_apply", { choice: { picked: { offered, accepted, schedule } } }),
  autoMoodle: (semester: number) =>
    invoke<{ report: SyncReport; waiting: number } | null>("moodle_auto", { semester }),
};
