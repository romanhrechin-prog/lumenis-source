import { useEffect, useRef, useState } from "react";
import { api, type Status, type Task, type TaskInput } from "../lib/api";
import { useFileDrop } from "../lib/drop";
import { pickFiles } from "../lib/files";
import { dayMonth } from "../lib/dates";
import { gradeValue, PRIORITIES, REMIND_HOURS, remindLabel, STATUSES, withoutExtension } from "../lib/labels";
import { useAction, useApp, useTopics } from "../lib/state";
import { Field, FormDialog } from "../ui";
import { DateField } from "../ui/DateField";
import { FileTile, RemoveFile } from "../ui/FileTile";
import { GradeDialog } from "./GradeDialog";
import { Subtasks } from "./Subtasks";
import { tr } from "../lib/i18n";

/** Вибране для завдання, якого ще немає в базі. */
type Pending = { path: string } | { url: string; name: string };

export function TaskDialog(props: { task?: Task; subject: number; topic?: number; onClose: () => void }) {
  const { task } = props;
  const { subjects, tasks, grades, study, refresh, notify } = useApp();
  const act = useAction();
  const topics = useTopics(props.subject) ?? [];
  const [form, setForm] = useState<TaskInput>(
    task ?? {
      topic_id: props.topic ?? null,
      title: "",
      description: "",
      due_date: null,
      due_time: null,
      status: "todo",
      priority: 1,
      remind_hours: null,
      subtasks: [],
    },
  );
  const set = (change: Partial<TaskInput>) => setForm((f) => ({ ...f, ...change }));

  const [pending, setPending] = useState<Pending[]>([]);
  const [linking, setLinking] = useState(false);
  const [grading, setGrading] = useState(false);
  const grade = task && grades.find((g) => g.task_id === task.id);
  const remind = form.remind_hours ?? study.remind_hours;
  const hint = useRemindHint(form.due_date, form.due_time, remind);
  // «Без терміну» знято, але дату ще не вибрано.
  const [dated, setDated] = useState(false);
  const dueDate = useRef<HTMLInputElement>(null);
  // Якщо файл не скопіювався, повторне збереження не повинно створити друге завдання.
  const created = useRef<number>(null);
  // Список файлів змінюється, поки вікно відкрите.
  const files = tasks.find((t) => t.id === task?.id)?.files ?? [];
  // Без назви завдання називається як перший прикріплений файл.
  const attached = [...files.filter((f) => !f.url).map((f) => f.name), ...pending.flatMap((p) => ("path" in p ? fileName(p.path) : []))];
  const suggested = attached.length ? withoutExtension(attached[0]) : "";

  const add = (items: Pending[]) => {
    if (!task) return setPending((p) => [...p, ...items]);
    return act(() => attach(task.id, items));
  };
  const attach = async (id: number, items: Pending[], done?: (item: Pending) => void) => {
    for (const item of items) {
      await ("path" in item ? api.addTaskFiles(id, [item.path]) : api.addTaskLink(id, item.url, item.name));
      done?.(item);
    }
  };
  const choose = async () => {
    try {
      add((await pickFiles(tr("Файли з умовою завдання"))).map((path) => ({ path })));
    } catch (e) {
      notify(String(e));
    }
  };
  // Наявне завдання приймає перетягнуті файли через App, як і його рядок.
  useFileDrop((zone, paths) => {
    if (zone === "new-task") add(paths.map((path) => ({ path })));
  });

  return (
    <>
      <FormDialog
        title={task ? tr("Завдання") : tr("Нове завдання")}
        subtitle={subjects.find((s) => s.id === props.subject)?.name}
        submit={task ? tr("Зберегти") : tr("Створити")}
        onClose={props.onClose}
        onSave={async () => {
          if (dated && !form.due_date) throw tr("Вибери дату здачі або познач «Без терміну».");
          const title = form.title.trim() || suggested;
          if (!title) throw tr("Введи назву або додай файл: тоді завдання назветься як він.");
          const input = { ...form, title };
          if (task) {
            await api.updateTask(task.id, input);
          } else {
            if (created.current) await api.updateTask(created.current, input);
            else created.current = await api.createTask(props.subject, input);
            // Скопійовані файли зникнуть зі списку, а назва має лишитися та сама.
            set({ title });
            await attach(created.current, pending, (item) => setPending((p) => p.filter((x) => x !== item)));
          }
          await refresh();
        }}
        onDelete={
          task &&
          (async () => {
            await api.deleteTask(task.id);
            await refresh();
          })
        }
        deleteWarning={tr("Видалити завдання? Файли з умовою перейдуть у «Видалене», виконані роботи залишаться в темі.")}
      >
        <Field label={tr("Назва")}>
          <input
            className="input"
            placeholder={suggested || tr("Можна не вводити, якщо додаси файл")}
            value={form.title}
            onChange={(e) => set({ title: e.target.value })}
          />
        </Field>
        <Field label={tr("Тема")}>
          <select
            className="input"
            value={form.topic_id ?? ""}
            onChange={(e) => set({ topic_id: e.target.value ? Number(e.target.value) : null })}
          >
            <option value="">{tr("Без теми")}</option>
            {topics.map((t) => (
              <option key={t.id} value={t.id}>
                {t.number}. {t.title}
              </option>
            ))}
          </select>
        </Field>
        <div className="field">
          <div className="columns">
            <DateField
              label={tr("Здати до")}
              input={dueDate}
              unset={!form.due_date && !dated}
              value={form.due_date}
              onChange={(due_date) => {
                setDated(true);
                set({ due_date });
              }}
            />
            <Field label={tr("Час, якщо важливий")}>
              <input
                className="input"
                placeholder="23:59"
                value={form.due_time ?? ""}
                onChange={(e) => {
                  setDated(true);
                  set({ due_time: e.target.value || null });
                }}
              />
            </Field>
          </div>
          <label className="check">
            <input
              type="checkbox"
              checked={!form.due_date && !dated}
              onChange={(e) => {
                setDated(!e.target.checked);
                if (e.target.checked) set({ due_date: null, due_time: null });
                else dueDate.current!.focus();
              }}
            />
            {tr("Без терміну")}
          </label>
        </div>
        {form.due_date && (
          <div className="field">
            <Field label={tr("Нагадування")}>
              <select
                className="input"
                value={form.remind_hours ?? ""}
                onChange={(e) => set({ remind_hours: e.target.value === "" ? null : Number(e.target.value) })}
              >
                <option value="">{tr("Як у Налаштуваннях ({0})", remindLabel(study.remind_hours).toLowerCase())}</option>
                {[...new Set([0, ...REMIND_HOURS, ...(form.remind_hours === null ? [] : [form.remind_hours])])].map((h) => (
                  <option key={h} value={h}>
                    {remindLabel(h)}
                  </option>
                ))}
              </select>
            </Field>
            {hint && <p className="muted small">{hint}</p>}
          </div>
        )}
        <div className="columns">
          <Field label={tr("Статус")}>
            <select className="input" value={form.status} onChange={(e) => set({ status: e.target.value as Status })}>
              {Object.entries(STATUSES).map(([id, label]) => (
                <option key={id} value={id}>
                  {label}
                </option>
              ))}
            </select>
          </Field>
          <Field label={tr("Пріоритет")}>
            <select
              className="input"
              value={form.priority}
              onChange={(e) => set({ priority: Number(e.target.value) })}
            >
              {PRIORITIES.map((label, i) => (
                <option key={label} value={i}>
                  {label}
                </option>
              ))}
            </select>
          </Field>
        </div>
        <Subtasks items={form.subtasks} onChange={(subtasks) => set({ subtasks })} />
        {task && (grade || form.status === "done") && (
          <div className="field">
            <span>{tr("Оцінка")}</span>
            <div className="grade-line">
              {grade && <strong>{gradeValue(grade)}</strong>}
              <button type="button" className="link" onClick={() => setGrading(true)}>
                {grade ? tr("Змінити") : tr("+ Додати оцінку")}
              </button>
            </div>
          </div>
        )}
        <Field label={tr("Опис")}>
          <textarea className="input" value={form.description} onChange={(e) => set({ description: e.target.value })} />
        </Field>
        <div className="field" data-drop={task ? `task:${task.id}` : "new-task"}>
          <span>{tr("Файли з умовою")}</span>
          {files.length + pending.length > 0 && (
            <ul className="file-tiles compact">
              {files.map((f) => (
                <FileTile
                  key={f.id}
                  file={f}
                  from={{ kind: "task", id: f.id }}
                  place={task!.title}
                  small
                  picture
                  actions={
                    <RemoveFile
                      name={f.name}
                      onClick={() =>
                        act(async () => {
                          await api.deleteTaskFile(f.id);
                          notify(
                            f.url ? tr("Посилання видалено.") : tr("«{0}» перенесено в папку «Видалене».", f.name),
                          );
                        })
                      }
                    />
                  }
                />
              ))}
              {pending.map((item, i) => {
                const file = "path" in item ? { name: fileName(item.path), url: null } : item;
                return (
                  <FileTile
                    key={i}
                    file={{ ...file, size: 0, missing: false }}
                    from={null}
                    place=""
                    small
                    actions={
                      <RemoveFile
                        name={file.name || file.url!}
                        onClick={() => setPending((p) => p.filter((x) => x !== item))}
                      />
                    }
                  />
                );
              })}
            </ul>
          )}
          {linking ? (
            <LinkFields
              onAdd={(url, name) => {
                setLinking(false);
                add([{ url, name }]);
              }}
              onCancel={() => setLinking(false)}
            />
          ) : (
            <>
              <button type="button" className="drop" onClick={choose}>
                {tr("+ Перетягни файли від викладача сюди або натисни, щоб вибрати")}
              </button>
              <button type="button" className="link small" onClick={() => setLinking(true)}>
                {tr("+ Посилання")}
              </button>
            </>
          )}
        </div>
      </FormDialog>
      {grading && task && (
        <GradeDialog subject={props.subject} grade={grade} task={task} onClose={() => setGrading(false)} />
      )}
    </>
  );
}

const fileName = (path: string) => path.split("/").pop()!;

/** Коли саме прийде нагадування: години до терміну самі по собі мало що кажуть. */
function useRemindHint(date: string | null, time: string | null, hours: number): string {
  const [hint, setHint] = useState("");
  useEffect(() => {
    let current = true;
    setHint("");
    if (!date || !hours || (time && !/^\d{1,2}:\d{2}$/.test(time.trim()))) return;
    api.remindTime(date, time?.trim() || null, hours).then(
      ({ at, passed }) => {
        const [day, clock] = at.split("T");
        const moment = tr("{0} о {1}", dayMonth(day), clock.slice(0, 5));
        if (current) setHint(passed ? tr("Цей момент уже минув ({0}), тож нового сповіщення не буде.", moment) : tr("Нагадаю {0}.", moment));
      },
      () => {},
    );
    return () => {
      current = false;
    };
  }, [date, time, hours]);
  return hint;
}

/** Без власного вікна: форма всередині форми неможлива. */
function LinkFields(props: { onAdd: (url: string, name: string) => void; onCancel: () => void }) {
  const [url, setUrl] = useState("");
  const [name, setName] = useState("");
  const add = () => (url.trim() ? props.onAdd(url.trim(), name.trim()) : props.onCancel());
  const enter = (e: React.KeyboardEvent) => {
    if (e.key !== "Enter") return;
    e.preventDefault();
    add();
  };
  return (
    <div className="link-fields" onKeyDown={enter}>
      <input
        className="input"
        aria-label={tr("Адреса")}
        placeholder="https://"
        autoFocus
        value={url}
        onChange={(e) => setUrl(e.target.value)}
      />
      <input
        className="input"
        aria-label={tr("Назва посилання")}
        placeholder={tr("Назва, якщо потрібна")}
        value={name}
        onChange={(e) => setName(e.target.value)}
      />
      <button type="button" className="button" onClick={add}>
        {tr("Додати")}
      </button>
    </div>
  );
}
