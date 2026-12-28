import { ListChecks, Paperclip } from "lucide-react";
import { useState } from "react";
import { api, type Task } from "../lib/api";
import { pickFiles } from "../lib/files";
import { due, gradeValue } from "../lib/labels";
import { useAction, useApp } from "../lib/state";
import { FileTile } from "../ui/FileTile";
import { tr } from "../lib/i18n";

export function Due({ task }: { task: Task }) {
  const { grades } = useApp();
  const label = due(task);
  const grade = grades.find((g) => g.task_id === task.id);
  return (
    <>
      {grade && <strong title={tr("Оцінка")}>{gradeValue(grade)}</strong>}
      {label && <span className={`due ${label.tone}`}>{label.text}</span>}
    </>
  );
}

/**
 * Рядок завдання: позначка «виконано», назва, файли з умовою, термін. Клік відкриває
 * завдання. Файли можна перетягнути просто на рядок, їх приймає App.
 */
export function TaskRow(props: { task: Task; note?: string; hideDue?: boolean; onOpen: () => void }) {
  const { task } = props;
  const act = useAction();
  const done = task.status === "done";
  const [expanded, setExpanded] = useState(false);
  const steps = task.subtasks.filter((s) => s.done).length;
  const attach = () =>
    act(async () => {
      const paths = await pickFiles(tr("Файли з умовою завдання"));
      if (paths.length) await api.addTaskFiles(task.id, paths);
    });
  return (
    <li className={done ? "task done" : "task"} data-drop={`task:${task.id}`}>
      <div>
        <input
          type="checkbox"
          aria-label={tr("Виконано: {0}", task.title)}
          checked={done}
          onChange={(e) => act(() => api.setTaskDone(task.id, e.target.checked))}
        />
        <div className="grow">
          <button className="task-open" onClick={props.onOpen}>
            <div className="task-title">
              {task.priority === 2 && !done && <span className="warning">! </span>}
              {task.title}
            </div>
            {props.note && <div className="muted small ellipsis">{props.note}</div>}
          </button>
          {task.files.length > 0 && (
            <ul className="file-tiles compact">
              {task.files.map((f) => (
                <FileTile key={f.id} file={f} from={{ kind: "task", id: f.id }} place={task.title} small picture />
              ))}
            </ul>
          )}
        </div>
        <div className="task-side">
          {task.subtasks.length > 0 && (
            <button
              className="steps"
              aria-expanded={expanded}
              aria-label={tr("Підзадачі «{0}»: виконано {1} з {2}", task.title, steps, task.subtasks.length)}
              title={tr("Підзадачі")}
              onClick={() => setExpanded(!expanded)}
            >
              <ListChecks size={15} /> {steps}/{task.subtasks.length}
            </button>
          )}
          {!props.hideDue && <Due task={task} />}
          <button className="attach" aria-label={tr("Прикріпити файл до «{0}»", task.title)} title={tr("Прикріпити файл з умовою")} onClick={attach}>
            <Paperclip size={15} />
          </button>
        </div>
      </div>
      {expanded && task.subtasks.length > 0 && (
        <ul className="subtasks">
          {task.subtasks.map((s) => (
            <li key={s.id}>
              <label className={s.done ? "check done" : "check"}>
                <input
                  type="checkbox"
                  checked={s.done}
                  onChange={(e) => act(() => api.setSubtaskDone(s.id!, e.target.checked))}
                />
                <span>{s.title}</span>
              </label>
            </li>
          ))}
        </ul>
      )}
    </li>
  );
}
