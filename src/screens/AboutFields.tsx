import type { About } from "../lib/api";
import { subjectLabel } from "../lib/labels";
import { useApp } from "../lib/state";
import { tr } from "../lib/i18n";

/** Над чим працюєш: предмет, його завдання і кілька слів. */
export function AboutFields(props: { value: About; onChange: (about: About) => void }) {
  const { value, onChange } = props;
  const { subjects, tasks } = useApp();
  // Виконане завдання лишається в списку, лише якщо його вже вибрано.
  const own = tasks.filter(
    (t) => t.subject_id === value.subject_id && (t.status !== "done" || t.id === value.task_id),
  );
  return (
    <>
      <select
        className="input"
        aria-label={tr("Предмет")}
        value={value.subject_id ?? ""}
        onChange={(e) =>
          onChange({ ...value, subject_id: e.target.value ? Number(e.target.value) : null, task_id: null })
        }
      >
        <option value="">{tr("Без предмета")}</option>
        {subjects.map((s) => (
          <option key={s.id} value={s.id}>
            {subjectLabel(s.name, s.kind)}
          </option>
        ))}
      </select>
      {own.length > 0 && (
        <select
          className="input"
          aria-label={tr("Завдання")}
          value={value.task_id ?? ""}
          onChange={(e) => onChange({ ...value, task_id: e.target.value ? Number(e.target.value) : null })}
        >
          <option value="">{tr("Без завдання")}</option>
          {own.map((t) => (
            <option key={t.id} value={t.id}>
              {t.title}
            </option>
          ))}
        </select>
      )}
      <input
        className="input"
        aria-label={tr("Що робиш")}
        placeholder={tr("Що робиш? Наприклад, конспект лекції")}
        maxLength={200}
        value={value.note}
        onChange={(e) => onChange({ ...value, note: e.target.value })}
      />
    </>
  );
}
