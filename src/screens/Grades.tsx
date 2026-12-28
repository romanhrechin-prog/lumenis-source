import { useState } from "react";
import type { Grade, Subject, Task, Topic } from "../lib/api";
import { dayMonth } from "../lib/dates";
import { gradeValue, mark } from "../lib/labels";
import { Empty } from "../ui";
import { GradeDialog } from "./GradeDialog";
import { tr } from "../lib/i18n";

/** Вкладка «Оцінки» на сторінці предмета. */
export function GradesTab(props: { subject: Subject; grades: Grade[]; tasks: Task[]; topics: Topic[] }) {
  const { subject, grades, tasks, topics } = props;
  const [editing, setEditing] = useState<Grade | "new" | null>(null);

  const topicOf = (grade: Grade) => {
    const id = tasks.find((t) => t.id === grade.task_id)?.topic_id;
    const topic = topics.find((t) => t.id === id);
    return topic ? tr("Тема {0} · {1}", topic.number, topic.title) : tr("Без теми");
  };
  const dialog = editing && (
    <GradeDialog
      subject={subject.id}
      grade={editing === "new" ? undefined : editing}
      onClose={() => setEditing(null)}
    />
  );

  if (grades.length === 0) {
    return (
      <Empty
        title={tr("Оцінок ще немає")}
        text={tr("Додай оцінку за колоквіум, тест чи завдання у шкалі 2–5, у відсотках або просто «Pozytywna» чи «Negatywna». Середній бал Lumenis порахує сам.")}
      >
        <button className="button primary" onClick={() => setEditing("new")}>
          {tr("+ Додати оцінку")}
        </button>
        {dialog}
      </Empty>
    );
  }

  const [latest] = grades;
  const marks = grades.flatMap((g) => g.mark ?? []);
  const passes = grades.filter((g) => g.unit === "pass");
  const facts: [string, string][] = [
    [tr("Оцінок"), String(grades.length)],
    passes.length
      ? ["Pozytywna / Negatywna", `${passes.filter((g) => g.value).length} / ${passes.filter((g) => !g.value).length}`]
      : [tr("У відсотках"), String(grades.filter((g) => g.unit === "percent").length)],
    [tr("Найвища"), marks.length ? mark(Math.max(...marks)) : "—"],
    [tr("Остання"), latest.unit === "percent" ? `${gradeValue(latest)} → ${mark(latest.mark!)}` : gradeValue(latest)],
  ];
  return (
    <div className="grades">
      <dl className="grade-facts">
        <div>
          <dt>{tr("Середній бал предмета")}</dt>
          <dd className="big">
            {subject.average === null ? (
              <small>{tr("ще немає оцінок із числом")}</small>
            ) : (
              <>
                {mark(subject.average)} <small>{tr("зі шкали 2–5")}</small>
              </>
            )}
          </dd>
        </div>
        {facts.map(([label, value]) => (
          <div key={label}>
            <dt>{label}</dt>
            <dd>{value}</dd>
          </div>
        ))}
      </dl>
      <section>
        <div className="section-title">
          <h2>{tr("Усі роботи")}</h2>
          <span className="muted small">{tr("% переводяться у шкалу 2–5 за таблицею з Налаштувань")}</span>
        </div>
        <div className="grade-row head">
          <span>{tr("Робота")}</span>
          <span>{tr("Тема")}</span>
          <span>{tr("Дата")}</span>
          <span>{tr("Тип")}</span>
          <span>{tr("Оцінка")}</span>
        </div>
        <ul className="rows">
          {grades.map((g) => (
            <li key={g.id}>
              <button className="grade-row" onClick={() => setEditing(g)}>
                <span className="ellipsis">{g.title}</span>
                <span className="secondary ellipsis">{topicOf(g)}</span>
                <span className="secondary">{dayMonth(g.date)}</span>
                <span className="secondary">{{ scale: "2–5", percent: "%", pass: tr("без числа") }[g.unit]}</span>
                <span>
                  <strong>{gradeValue(g)}</strong>
                  {g.unit === "percent" && <span className="muted small"> → {mark(g.mark!)}</span>}
                </span>
              </button>
            </li>
          ))}
        </ul>
        <button className="button primary add-grade" onClick={() => setEditing("new")}>
          {tr("+ Додати оцінку")}
        </button>
      </section>
      {dialog}
    </div>
  );
}
