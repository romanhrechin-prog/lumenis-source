import { X } from "lucide-react";
import { useState } from "react";
import { createPortal } from "react-dom";
import type { BlockHosts } from "../editor/sections";
import { Editor } from "../editor/Editor";
import { api, type Role, type Task, type Topic, type TopicFile } from "../lib/api";
import { short } from "../lib/dates";
import { newTaskZone, useFileDrop } from "../lib/drop";
import { pickFiles } from "../lib/files";
import { useLinks } from "../lib/links";
import { fileNote, fileType } from "../lib/labels";
import { topicSource, usePage } from "../lib/page";
import { useAction, useApp, useTopicFiles } from "../lib/state";
import { TitleInput } from "../ui";
import { FileTile, RemoveFile } from "../ui/FileTile";
import { ShareButton } from "../ui/ShareButton";
import { TaskDialog } from "./TaskDialog";
import { TaskRow } from "./TaskRow";
import { LinkDialog, TemplateDialog } from "./TopicDialogs";
import { tr } from "../lib/i18n";

const STATUS = { saved: tr("Збережено"), saving: tr("Зберігаю…"), failed: tr("Не збережено") };

/** Елементи для блоків усередині тексту: редактор їх розставляє, React наповнює. */
function createHosts(): BlockHosts {
  const host = () => {
    const element = document.createElement("div");
    element.className = "block";
    return element;
  };
  return { materials: host(), tasks: host(), work: host() };
}

export function TopicPage({ topic, tasks }: { topic: Topic; tasks: Task[] }) {
  const { notify, refresh, go, semester, openFile } = useApp();
  const act = useAction();
  const files = useTopicFiles(topic.id);
  const { content, status, change } = usePage(topicSource(topic.id));
  const links = useLinks({ semester: semester.id, subject: topic.subject_id }, (note, subject) =>
    go(
      subject === topic.subject_id
        ? { screen: "subjects", subject, tab: "notes", note }
        : { screen: "notes", note },
    ),
  );
  const [hosts] = useState(createHosts);
  const [task, setTask] = useState<Task | "new" | null>(null);
  const [linking, setLinking] = useState(false);
  const [templating, setTemplating] = useState(false);

  const materials = files.filter((f) => f.role === "material");
  const works = files.filter((f) => f.role === "work");
  const ready = works.filter((f) => !f.missing);
  const done = tasks.filter((t) => t.status === "done").length;

  const add = (role: Role, paths: string[]) => act(() => api.addFiles(topic.id, role, paths));
  const choose = async (role: Role) => {
    try {
      const paths = await pickFiles(tr("Додати файли до теми"));
      if (paths.length) await add(role, paths);
    } catch (e) {
      notify(String(e));
    }
  };
  useFileDrop((zone, paths) => {
    if (zone === "material" || zone === "work") add(zone, paths);
  });

  const show = (file: TopicFile) => openFile({ kind: "topic", id: file.id }, file, tr("Тема {0}", topic.number));
  const remove = (file: TopicFile) =>
    act(async () => {
      await api.deleteFile(file.id);
      notify(file.url ? tr("Посилання видалено.") : tr("«{0}» перенесено в папку «Видалене».", file.name));
    });

  // Файл, кинутий повз наявні завдання, стає новим: див. App.
  const newTask = newTaskZone(topic.subject_id, topic.id);

  const materialsBlock = (
    <div className="chips" data-drop="material">
      {materials.map((f) => (
        <button key={f.id} className="file-chip" title={fileNote(f)} onClick={() => show(f)}>
          <span className="badge">{fileType(f)}</span>
          <span className="ellipsis">{f.name}</span>
        </button>
      ))}
      {materials.length === 0 && (
        <button className="drop" onClick={() => choose("material")}>
          {tr("+ Перетягни матеріали сюди або натисни, щоб вибрати")}
        </button>
      )}
    </div>
  );

  const tasksBlock = (
    <div data-drop={newTask}>
      {tasks.length > 0 && (
        <ul className="plain-tasks">
          {tasks.map((t) => (
            <TaskRow key={t.id} task={t} onOpen={() => setTask(t)} />
          ))}
        </ul>
      )}
      <button className="drop" onClick={() => setTask("new")}>
        {tr("+ Перетягни файл із завданням сюди або натисни, щоб додати")}
      </button>
    </div>
  );

  const workBlock = (
    <div data-drop="work">
      {works.length > 0 && (
        <ul className="file-tiles works">
          {works.map((f) => (
            <FileTile
              key={f.id}
              file={f}
              from={{ kind: "topic", id: f.id }}
              place={tr("Тема {0}", topic.number)}
              picture
              about={
                tasks.length > 0 ? (
                  <select
                    aria-label={tr("Завдання для {0}", f.name)}
                    title={tr("До якого завдання належить файл")}
                    value={f.task_id ?? ""}
                    onChange={(e) => act(() => api.setFileTask(f.id, e.target.value ? Number(e.target.value) : null))}
                  >
                    <option value="">{tr("без завдання")}</option>
                    {tasks.map((t) => (
                      <option key={t.id} value={t.id}>
                        {tr("до «{0}»", t.title)}
                      </option>
                    ))}
                  </select>
                ) : (
                  <span>
                    {fileNote(f)} · {short(f.added_on)}
                  </span>
                )
              }
              actions={
                <>
                  {!f.missing && <ShareButton files={[{ kind: "topic", id: f.id }]} label={tr("Поділитися «{0}»", f.name)} />}
                  <RemoveFile name={f.name} onClick={() => remove(f)} />
                </>
              }
            />
          ))}
        </ul>
      )}
      {ready.length > 1 && (
        <ShareButton
          files={ready.map((f) => ({ kind: "topic", id: f.id }))}
          label={tr("Поділитися всіма файлами")}
          text={tr("Поділитися всіма ({0})", ready.length)}
        />
      )}
      <button className="drop tall" onClick={() => choose("work")}>
        {tr("+ Перетягни фото або файл сюди, або натисни, щоб вибрати")}
        <small>{tr("Будь-який формат, можна кілька файлів")}</small>
      </button>
    </div>
  );

  return (
    <div className="topic">
      {content ? (
        <Editor
          key={content.version}
          text={content.text}
          hosts={hosts}
          onChange={change}
          label={tr("Сторінка теми")}
          links={links}
          title={
            <TitleInput
              value={topic.title}
              label={tr("Назва теми")}
              onSave={(title) =>
                act(() => api.updateTopic(topic.id, { number: topic.number, title, date: topic.date }))
              }
            />
          }
          tools={
            <>
              <span className={status === "failed" ? "error small" : "muted small"} role="status">
                {STATUS[status]}
              </span>
              <button className="template-button" onClick={() => setTemplating(true)}>
                {tr("Шаблон: Тема")}
              </button>
            </>
          }
        />
      ) : (
        <div />
      )}
      {createPortal(materialsBlock, hosts.materials)}
      {createPortal(tasksBlock, hosts.tasks)}
      {createPortal(workBlock, hosts.work)}

      <aside>
        <section data-drop="material">
          <div className="section-title">
            <h2>{tr("Матеріали теми")}</h2>
            <span className="muted">{materials.length}</span>
          </div>
          <ul className="cards">
            {materials.map((f) => (
              <li key={f.id}>
                <button className="grow" onClick={() => show(f)}>
                  <span className="badge">{fileType(f)}</span>
                  <span className="grow">
                    <div className="ellipsis">{f.name}</div>
                    <div className={f.missing ? "warning small" : "muted small"}>{fileNote(f)}</div>
                  </span>
                </button>
                <button className="link" aria-label={tr("Видалити {0}", f.name)} onClick={() => remove(f)}>
                  <X size={15} />
                </button>
              </li>
            ))}
          </ul>
          <div className="pair">
            <button className="button" onClick={() => choose("material")}>
              {tr("+ Файл")}
            </button>
            <button className="button" onClick={() => setLinking(true)}>
              {tr("+ Посилання")}
            </button>
          </div>
        </section>
        <section data-drop={newTask}>
          <div className="section-title">
            <h2>{tr("Завдання теми")}</h2>
            {tasks.length > 0 && (
              <span className="muted">
                {tr("{0} з {1}", done, tasks.length)}
              </span>
            )}
          </div>
          <ul className="cards">
            {tasks.map((t) => (
              <TaskRow key={t.id} task={t} onOpen={() => setTask(t)} />
            ))}
          </ul>
          <button className="button wide" onClick={() => setTask("new")}>
            {tr("+ Завдання")}
          </button>
        </section>
        <section>
          <button
            className={topic.done ? "button wide" : "button primary wide"}
            onClick={() => act(() => api.setTopicDone(topic.id, !topic.done))}
          >
            {topic.done ? tr("✓ Тему пройдено") : tr("Позначити тему як пройдену")}
          </button>
          <p className="muted small center">
            {topic.done ? tr("Натисни, щоб зняти позначку") : tr("Тема зарахується в прогрес предмета")}
          </p>
          <button className="link small center" onClick={() => act(() => api.openTopicFolder(topic.id))}>
            {tr("Відкрити папку теми")}
          </button>
        </section>
      </aside>

      {task && (
        <TaskDialog
          task={task === "new" ? undefined : task}
          subject={topic.subject_id}
          topic={topic.id}
          onClose={() => setTask(null)}
        />
      )}
      {linking && <LinkDialog topic={topic.id} onClose={() => setLinking(false)} />}
      {templating && (
        <TemplateDialog
          onClose={() => {
            setTemplating(false);
            refresh();
          }}
        />
      )}
    </div>
  );
}
