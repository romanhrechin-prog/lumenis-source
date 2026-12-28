import { ArrowUpRight } from "lucide-react";
import { type ReactNode, useEffect, useState } from "react";
import { sectionText } from "../editor/sections";
import { api, type Subject, type Task, type Topic } from "../lib/api";
import { newTaskZone } from "../lib/drop";
import { ago, dayMonth, full, today } from "../lib/dates";
import { filesCount, gradeValue, kindName, mark, STATUSES, tasksCount } from "../lib/labels";
import { type Route, type SubjectTab, useAction, useApp, useEvents, useNotes, useTopics } from "../lib/state";
import { Empty, PageHeader, Segmented } from "../ui";
import { GradesTab } from "./Grades";
import { NotesView } from "./Notes";
import { SubjectFiles } from "./SubjectFiles";
import { SubjectDialog } from "./SubjectDialog";
import { TaskDialog } from "./TaskDialog";
import { TaskRow } from "./TaskRow";
import { TopicDialog } from "./TopicDialogs";
import { TopicPage } from "./TopicPage";
import { plural, tr } from "../lib/i18n";

/** Тема останнього заняття; якщо дат немає — перша непройдена. */
function currentTopic(topics: Topic[]): Topic | undefined {
  const now = today();
  const held = topics.filter((t) => t.date && t.date <= now);
  if (held.length) return held.reduce((last, t) => (t.date! >= last.date! ? t : last));
  return topics.find((t) => !t.done) ?? topics[topics.length - 1];
}

export function SubjectPage(props: { subject: Subject; route: Route }) {
  const { subject, route } = props;
  const tab = route.tab ?? "overview";
  const { go, tasks, grades } = useApp();
  const act = useAction();
  const topics = useTopics(subject.id);
  const [editing, setEditing] = useState(false);
  const own = tasks.filter((t) => t.subject_id === subject.id);
  const notes = useNotes()?.filter((n) => n.subject_id === subject.id).length;
  const marks = grades.filter((g) => g.subject_id === subject.id);
  const linked = own.find((t) => t.id === route.task);
  const topic = topics?.find((t) => t.id === route.topic);

  const open = (next: SubjectTab, id?: number, replace?: boolean) =>
    go({ screen: "subjects", subject: subject.id, tab: next === "overview" ? undefined : next, topic: id }, replace);

  return (
    <div className="page">
      <div className="subject-header" data-color={subject.color}>
        <PageHeader
          subject={subject}
          title={topic ? tr("Тема {0} · {1}", topic.number, topic.title) : subject.name}
          subtitle={
            topic
              ? [topic.date && tr("Заняття {0}", full(topic.date)), tr("змінено {0}", ago(topic.updated_at)), tr("файл {0}.md", topic.folder)]
                  .filter(Boolean)
                  .join(" · ")
              : [kindName(subject.kind).title, subject.teacher].filter(Boolean).join(" · ")
          }
          crumbs={
            topic
              ? [
                  [tr("Предмети"), { screen: "subjects" }],
                  [subject.name, { screen: "subjects", subject: subject.id }],
                  [tr("Теми"), { screen: "subjects", subject: subject.id, tab: "topics" }],
                ]
              : [[tr("Предмети"), { screen: "subjects" }]]
          }
        />
        <div className="subject-bar">
          <Segmented
            value={tab}
            options={[
              ["overview", tr("Огляд")],
              ["topics", topics?.length ? tr("Теми ({0})", topics.length) : tr("Теми")],
              ["notes", notes ? tr("Нотатки ({0})", notes) : tr("Нотатки")],
              ["grades", marks.length ? tr("Оцінки ({0})", marks.length) : tr("Оцінки")],
            ]}
            onChange={(next) => open(next)}
          />
          <span className="grow" />
          {subject.url && (
            <button className="button" onClick={() => act(() => api.openUrl(subject.url))}>
              {tr("Сторінка предмета")} <ArrowUpRight size={15} />
            </button>
          )}
          <button className="button" onClick={() => setEditing(true)}>
            {topic ? tr("Редагувати тему") : tr("Редагувати")}
          </button>
        </div>
      </div>

      {topics &&
        (tab === "notes" ? (
          <NotesView
            subject={subject}
            note={route.note}
            onOpen={(note, replace) => go({ screen: "subjects", subject: subject.id, tab: "notes", note }, replace)}
          />
        ) : tab === "grades" ? (
          <GradesTab subject={subject} grades={marks} tasks={own} topics={topics} />
        ) : topic ? (
          <TopicPage key={topic.id} topic={topic} tasks={own.filter((t) => t.topic_id === topic.id)} />
        ) : topics.length === 0 && own.length === 0 ? (
          <>
            <FirstTopic subject={subject} onCreated={(id) => open("topics", id)} />
            <SubjectFiles subject={subject} />
          </>
        ) : tab === "overview" ? (
          <Overview subject={subject} topics={topics} tasks={own} onOpen={(id) => open("topics", id)} />
        ) : (
          <Topics subject={subject} topics={topics} tasks={own} onOpen={(id) => open("topics", id)} />
        ))}

      {linked && <TaskDialog key={linked.id} task={linked} subject={subject.id} onClose={() => open(tab, undefined, true)} />}
      {editing && !topic && <SubjectDialog subject={subject} onClose={() => setEditing(false)} />}
      {editing && topic && (
        <TopicDialog
          topic={topic}
          subject={subject.id}
          onDeleted={() => open("topics", undefined, true)}
          onClose={() => setEditing(false)}
        />
      )}
    </div>
  );
}

/** День останнього заняття предмета: така дата найімовірніша для нової теми. */
function useLastLesson(subject: number): string | null {
  const { semester } = useApp();
  const events = useEvents(semester.start_date, today());
  return events.filter((e) => e.subject_id === subject).pop()?.date ?? null;
}

function NewTopic(props: { subject: number; className: string; onCreated: (id: number) => void; children: ReactNode }) {
  const [creating, setCreating] = useState(false);
  const date = useLastLesson(props.subject);
  return (
    <>
      <button className={props.className} onClick={() => setCreating(true)}>
        {props.children}
      </button>
      {creating && (
        <TopicDialog
          subject={props.subject}
          date={date}
          onCreated={props.onCreated}
          onClose={() => setCreating(false)}
        />
      )}
    </>
  );
}

function FirstTopic({ subject, onCreated }: { subject: Subject; onCreated: (id: number) => void }) {
  const [adding, setAdding] = useState(false);
  return (
    <Empty
      title={tr("Тем ще немає")}
      text={tr("Додай тему, коли викладач її відкриє. Lumenis створить для неї сторінку з місцем для конспекту, матеріалів і виконаного завдання.")}
    >
      <NewTopic subject={subject.id} className="button primary" onCreated={onCreated}>
        {tr("+ Нова тема")}
      </NewTopic>
      <button className="link" onClick={() => setAdding(true)}>
        {tr("Або додай завдання без теми")}
      </button>
      {adding && <TaskDialog subject={subject.id} onClose={() => setAdding(false)} />}
    </Empty>
  );
}

interface TabProps {
  subject: Subject;
  topics: Topic[];
  tasks: Task[];
  onOpen: (topic: number) => void;
}

function Progress({ topics }: { topics: Topic[] }) {
  const done = topics.filter((t) => t.done).length;
  return (
    <div className="progress thick">
      <span style={{ width: `${topics.length ? (done / topics.length) * 100 : 0}%` }} />
    </div>
  );
}

function Overview({ subject, topics, tasks, onOpen }: TabProps) {
  const [task, setTask] = useState<Task | "new" | null>(null);
  const [all, setAll] = useState(false);
  const current = currentTopic(topics);
  const next = current && topics.find((t) => t.number > current.number && !t.done);
  const done = topics.filter((t) => t.done).length;
  const open = tasks.filter((t) => t.status !== "done");
  const shown = all ? tasks : open.slice(0, 5);
  const note = (t: Task) => {
    const topic = topics.find((x) => x.id === t.topic_id);
    return `${topic ? tr("Тема {0}", topic.number) : tr("Без теми")} · ${STATUSES[t.status]}`;
  };

  return (
    <>
      <div className="overview">
        <div>
          <section>
            <div className="section-title">
              <h2>{tr("Актуальна тема")}</h2>
              {current?.date && current.date <= today() && (
                <span className="muted small">{tr("за останнім заняттям · {0}", dayMonth(current.date))}</span>
              )}
            </div>
            {current ? (
              <CurrentTopic topic={current} tasks={tasks.filter((t) => t.topic_id === current.id)} onOpen={onOpen} />
            ) : (
              <p className="muted">{tr("Тем ще немає.")}</p>
            )}
          </section>
          <section data-drop={newTaskZone(subject.id, current?.id)}>
            <div className="section-title">
              <h2>{all ? tr("Усі завдання") : tr("Найближчі завдання")}</h2>
              <button className="link" onClick={() => setTask("new")}>
                {tr("+ Завдання")}
              </button>
            </div>
            {open.length === 0 && !all && <p className="muted">{tasks.length ? tr("Усе виконано.") : tr("Завдань ще немає.")}</p>}
            <ul className="rows">
              {shown.map((t) => (
                <TaskRow key={t.id} task={t} note={note(t)} onOpen={() => setTask(t)} />
              ))}
            </ul>
            <button className="drop" onClick={() => setTask("new")}>
              {tr("+ Перетягни файл із завданням сюди або натисни, щоб додати")}
            </button>
            {(all || tasks.length > shown.length) && (
              <button className="link small more" aria-expanded={all} onClick={() => setAll(!all)}>
                {all ? tr("Лише найближчі") : tr("Показати всі {0}", tasksCount(tasks.length))}
              </button>
            )}
          </section>
        </div>
        <div>
          <section>
            <div className="section-title">
              <h2>{tr("Прогрес тем")}</h2>
            </div>
            <div className="big">
              {topics.length ? Math.round((done / topics.length) * 100) : 0} <small>%</small>
            </div>
            <p className="secondary small">
              {tr("Пройдено {0} з {1}", done, topics.length)}
            </p>
            <Progress topics={topics} />
            {next && (
              <>
                <p className="muted small more">{tr("Наступна тема")}</p>
                <ul className="rows">
                  <li>
                    <button onClick={() => onOpen(next.id)}>
                      <span className="grow">
                        <div>
                          {tr("Тема {0} · {1}", next.number, next.title)}
                        </div>
                        {next.date && <div className="muted small">{tr("Заняття {0}", dayMonth(next.date))}</div>}
                      </span>
                      <span className="small">{tr("Відкрити →")}</span>
                    </button>
                  </li>
                </ul>
              </>
            )}
          </section>
          <LatestGrades subject={subject} />
        </div>
      </div>
      <SubjectFiles subject={subject} current={current?.id} />
      {task && (
        <TaskDialog
          task={task === "new" ? undefined : task}
          subject={subject.id}
          topic={current?.id}
          onClose={() => setTask(null)}
        />
      )}
    </>
  );
}

function LatestGrades({ subject }: { subject: Subject }) {
  const { grades, go } = useApp();
  const latest = grades.filter((g) => g.subject_id === subject.id).slice(0, 3);
  if (!latest.length) return null;
  const open = () => go({ screen: "subjects", subject: subject.id, tab: "grades" });
  return (
    <section>
      <div className="section-title">
        <h2>{tr("Оцінки")}</h2>
        <button className="link" onClick={open}>
          {subject.average === null ? tr("усі") : tr("середній бал {0}", mark(subject.average))} →
        </button>
      </div>
      <div className="grade-tiles">
        {latest.map((g) => (
          <button key={g.id} className="stat" onClick={open}>
            <strong className={g.unit === "pass" ? "word" : undefined}>{gradeValue(g)}</strong>
            <span className="ellipsis">{g.title}</span>
            <span className="muted small">{dayMonth(g.date)}</span>
          </button>
        ))}
      </div>
    </section>
  );
}

function CurrentTopic(props: { topic: Topic; tasks: Task[]; onOpen: (id: number) => void }) {
  const { topic, tasks } = props;
  const { notify } = useApp();
  const [notes, setNotes] = useState("");
  useEffect(() => {
    api.page(topic.id).then(
      (page) => setNotes(sectionText(page, "notes")),
      (e) => notify(String(e)),
    );
  }, [topic.id, topic.updated_at, notify]);
  const words = notes.split(/\s+/).filter((w) => /[\p{L}\p{N}]/u.test(w)).length;
  const done = tasks.filter((t) => t.status === "done").length;

  return (
    <>
      <div className="current-topic">
        <div className="grow">
          <h2>
            {tr("Тема {0} · {1}", topic.number, topic.title)}
          </h2>
          <p className="muted small">
            {tr("{0} · змінено {1}", words ? tr("Конспект: {0}", plural(words, "слово", "слова", "слів")) : tr("Конспект порожній"), ago(topic.updated_at))}
          </p>
        </div>
        <button className="button primary" onClick={() => props.onOpen(topic.id)}>
          {tr("Відкрити тему →")}
        </button>
      </div>
      <dl className="facts">
        <div>
          <dt>{tr("Матеріали")}</dt>
          <dd>{topic.materials || tr("немає")}</dd>
        </div>
        <div>
          <dt>{tr("Завдання теми")}</dt>
          <dd>{tasks.length ? tr("{0} з {1} виконано", done, tasks.length) : tr("немає")}</dd>
        </div>
        <div>
          <dt>{tr("Виконане завдання")}</dt>
          <dd className={!topic.works && tasks.length ? "warning" : undefined}>
            {topic.works ? filesCount(topic.works) : tr("не завантажено")}
          </dd>
        </div>
      </dl>
    </>
  );
}

function Topics({ subject, topics, tasks, onOpen }: TabProps) {
  const [task, setTask] = useState<Task | null>(null);
  const current = currentTopic(topics);
  const done = topics.filter((t) => t.done).length;

  const row = (topic: Topic) => {
    const own = tasks.filter((t) => t.topic_id === topic.id);
    const unfinished = own.some((t) => t.status !== "done");
    const state = unfinished ? "unfinished" : topic.done ? "passed" : undefined;
    const files = topic.materials + topic.works;
    return (
      <li key={topic.id} className={topic === current ? "current" : undefined} data-drop={newTaskZone(subject.id, topic.id)}>
        <button onClick={() => onOpen(topic.id)}>
          <span className="grow">
            <div>
              <span className="muted">{topic.number}.</span> {topic.title}
            </div>
            <div className="muted small">{files ? filesCount(files) : tr("без файлів")}</div>
          </span>
          <span className="secondary small">{topic.date && full(topic.date)}</span>
          <span
            className={`state ${state ?? ""}`}
            title={state && { unfinished: tr("Є невиконані завдання"), passed: tr("Тему пройдено") }[state]}
          />
        </button>
        {own.length > 0 && (
          <ul className="topic-tasks">
            {own.map((t) => (
              <TaskRow key={t.id} task={t} onOpen={() => setTask(t)} />
            ))}
          </ul>
        )}
      </li>
    );
  };

  return (
    <div className="topics">
      <div>
        {topics.length ? (
          <ul className="timeline">{topics.map(row)}</ul>
        ) : (
          <p className="muted">{tr("Тем ще немає. Завдання без теми — у вкладці «Огляд».")}</p>
        )}
      </div>
      <aside>
        <h2>{tr("Прогрес курсу")}</h2>
        <div className="big">
          {tr("{0} з {1}", done, topics.length)}
        </div>
        <p className="secondary small">{tr("тем пройдено")}</p>
        <Progress topics={topics} />
        <p className="legend">
          <span className="state passed" /> {tr("Тему пройдено")}
        </p>
        <p className="legend">
          <span className="state unfinished" /> {tr("Є невиконані завдання")}
        </p>
        <NewTopic subject={subject.id} className="button primary" onCreated={onOpen}>
          {tr("+ Нова тема")}
        </NewTopic>
      </aside>
      {task && <TaskDialog task={task} subject={subject.id} onClose={() => setTask(null)} />}
    </div>
  );
}
