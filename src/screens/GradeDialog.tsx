import { useState } from "react";
import { api, type Grade, type Task, type Unit } from "../lib/api";
import { today } from "../lib/dates";
import { mark, MARKS, PASS } from "../lib/labels";
import { useApp } from "../lib/state";
import { Field, FormDialog, Segmented } from "../ui";
import { DateField } from "../ui/DateField";
import { tr } from "../lib/i18n";

const SCALE = [2, ...MARKS].reverse();

export function GradeDialog(props: { subject: number; grade?: Grade; task?: Task; onClose: () => void }) {
  const { grade } = props;
  const { subjects, tasks, grades, study, refresh } = useApp();
  const [task, setTask] = useState(grade ? grade.task_id : (props.task?.id ?? null));
  const [title, setTitle] = useState(grade?.title ?? props.task?.title ?? "");
  const [unit, setUnit] = useState<Unit>(grade?.unit ?? "scale");
  const [passed, setPassed] = useState(grade?.unit === "pass" ? grade.value : 1);
  const [scale, setScale] = useState(grade?.unit === "scale" ? grade.value : 5);
  const [percent, setPercent] = useState(grade?.unit === "percent" ? mark(grade.value) : "");
  const [date, setDate] = useState<string | null>(grade?.date ?? today());

  // Завдання з іншою оцінкою вибрати не можна.
  const free = tasks.filter(
    (t) => t.subject_id === props.subject && (t.id === task || !grades.some((g) => g.task_id === t.id && g !== grade)),
  );
  const value =
    unit === "scale"
      ? scale
      : unit === "pass"
        ? passed
        : Number(percent.trim().replace(",", ".").replace(/\s*%$/, ""));
  const converted = [2, ...MARKS][study.scale.filter((limit) => value >= limit).length];

  const choose = (id: number | null) => {
    const before = tasks.find((t) => t.id === task)?.title;
    setTask(id);
    const next = tasks.find((t) => t.id === id)?.title;
    if (next && (!title.trim() || title === before)) setTitle(next);
  };

  return (
    <FormDialog
      title={grade ? tr("Оцінка") : tr("Нова оцінка")}
      subtitle={subjects.find((s) => s.id === props.subject)?.name}
      submit={grade ? tr("Зберегти") : tr("Додати")}
      onClose={props.onClose}
      onSave={async () => {
        if (unit === "percent" && (!percent.trim() || Number.isNaN(value))) throw tr("Введи відсотки числом, наприклад 86.");
        if (!date) throw tr("Вибери дату.");
        const input = { task_id: task, title, unit, value, date };
        await (grade ? api.updateGrade(grade.id, input) : api.createGrade(props.subject, input));
        await refresh();
      }}
      onDelete={
        grade &&
        (async () => {
          await api.deleteGrade(grade.id);
          await refresh();
        })
      }
    >
      <Field label={tr("Робота")}>
        <input
          className="input"
          placeholder={tr("Наприклад, Kolokwium 1")}
          value={title}
          onChange={(e) => setTitle(e.target.value)}
        />
      </Field>
      {(free.length > 0 || task !== null) && (
        <Field label={tr("Завдання")}>
          <select
            className="input"
            value={task ?? ""}
            onChange={(e) => choose(e.target.value ? Number(e.target.value) : null)}
          >
            <option value="">{tr("Без завдання")}</option>
            {free.map((t) => (
              <option key={t.id} value={t.id}>
                {t.title}
              </option>
            ))}
          </select>
        </Field>
      )}
      <div className="field">
        <span>{tr("Оцінка")}</span>
        <div className="grade-line">
          <Segmented<Unit>
            value={unit}
            options={[
              ["scale", "2–5"],
              ["percent", "%"],
              ["pass", tr("Без числа")],
            ]}
            onChange={setUnit}
          />
          {unit === "pass" ? (
            <select
              className="input short"
              aria-label={tr("Оцінка")}
              value={passed}
              onChange={(e) => setPassed(Number(e.target.value))}
            >
              {[1, 0].map((id) => (
                <option key={id} value={id}>
                  {PASS[id]}
                </option>
              ))}
            </select>
          ) : unit === "scale" ? (
            <select
              className="input short"
              aria-label={tr("Оцінка")}
              value={scale}
              onChange={(e) => setScale(Number(e.target.value))}
            >
              {[...new Set([scale, ...SCALE])]
                .sort((a, b) => b - a)
                .map((m) => (
                  <option key={m} value={m}>
                    {mark(m)}
                  </option>
                ))}
            </select>
          ) : (
            <>
              <input
                className="input short"
                aria-label={tr("Відсотки")}
                inputMode="decimal"
                placeholder="86"
                value={percent}
                onChange={(e) => setPercent(e.target.value)}
              />
              {percent.trim() && value >= 0 && value <= 100 && <span className="muted">→ {mark(converted)}</span>}
            </>
          )}
        </div>
        {unit === "pass" && <p className="muted small">{tr("Така оцінка не входить у середній бал.")}</p>}
      </div>
      <DateField label={tr("Дата")} required value={date} onChange={setDate} />
    </FormDialog>
  );
}
