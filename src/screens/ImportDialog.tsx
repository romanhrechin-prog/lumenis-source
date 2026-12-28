import { open } from "@tauri-apps/plugin-dialog";
import { Fragment, useEffect, useState } from "react";
import { api, type ImportPreview, type ImportRequest, type PreviewCourse, type Profile } from "../lib/api";
import { full } from "../lib/dates";
import { kindName, lessonsCount, shortGroup, subjectsCount, summaryText } from "../lib/labels";
import { useApp } from "../lib/state";
import { Dialog } from "../ui";
import { plural, tr, translate } from "../lib/i18n";

export async function pickScheduleFile(): Promise<string | null> {
  return open({ multiple: false, filters: [{ name: tr("Розклад Excel"), extensions: ["xlsx"] }] });
}

function remarks(course: PreviewCourse): string {
  return [
    course.exists && tr("вже є"),
    course.subgroup && `gr.${course.subgroup}`,
    course.shared_with.length === 1 && tr("разом з {0}", shortGroup(course.shared_with[0])),
    course.lessons.length > 0 && course.lessons.every((l) => l.online) && tr("онлайн"),
  ]
    .filter(Boolean)
    .join(" · ");
}

/** Поле спеціалізації серед вибраного; решта — ключі предметів із підгрупами. */
const SPECIALIZATION = "";

export function ImportDialog(props: {
  path: string;
  /** Спеціалізація, яку Lumenis визначив за курсами на платформі. */
  guess?: string | null;
  onClose: (imported?: string) => void;
}) {
  const { path, guess, onClose } = props;
  const { semester, refresh, notify } = useApp();
  const [request, setRequest] = useState<ImportRequest>({
    path,
    profile: guess ? { specialization: guess, subgroups: {} } : null,
    skipped: [],
  });
  // Під час першого імпорту нічого не вибираємо мовчки: чужа група означала б чужий розклад.
  const first = !semester.import_profile;
  const [picked, setPicked] = useState<string[]>(guess ? [SPECIALIZATION] : []);
  const [preview, setPreview] = useState<ImportPreview>();
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [showChanges, setShowChanges] = useState(false);

  useEffect(() => {
    let current = true;
    api.previewImport(semester.id, request).then(
      (found) => {
        if (!current) return;
        setPreview(found);
        setError("");
      },
      (e) => {
        if (!current) return;
        setPreview(undefined);
        setError(String(e));
      },
    );
    return () => {
      current = false;
    };
  }, [semester.id, request]);

  const change = (update: Partial<ImportRequest>) => setRequest((r) => ({ ...r, ...update }));
  const chooseAnother = async () => {
    const other = await pickScheduleFile();
    if (!other) return;
    setPicked([]);
    change({ path: other, profile: null, skipped: [] });
  };

  const apply = async (createSubjects: boolean) => {
    setBusy(true);
    try {
      const summary = await api.applyImport(semester.id, request, createSubjects);
      await refresh();
      notify(tr("Розклад імпортовано: {0}", summaryText(summary)));
      onClose(preview?.first_date ?? undefined);
    } catch (e) {
      setError(String(e));
      setBusy(false);
    }
  };

  if (!preview) {
    return (
      <Dialog
        title={tr("Імпорт розкладу")}
        onClose={() => onClose()}
        footer={
          error && (
            <button className="button primary" onClick={chooseAnother}>
              {tr("Вибрати інший файл")}
            </button>
          )
        }
      >
        {error ? <p className="error">{error}</p> : <p className="secondary">{tr("Читаю файл…")}</p>}
      </Dialog>
    );
  }

  const { profile, summary } = preview;
  const pick = (field: string, next: Profile) => {
    // В іншої спеціалізації підгрупи можуть бути інші.
    setPicked((old) => (field === SPECIALIZATION ? [field] : [...old, field]));
    change(field === SPECIALIZATION ? { profile: next, skipped: [] } : { profile: next });
  };
  const chosen = (field: string, options: unknown[]) => !first || options.length === 1 || picked.includes(field);
  const specialized = chosen(SPECIALIZATION, preview.specializations);
  const ready = specialized && preview.subgroups.every((g) => chosen(g.subject, g.options));
  const selected = preview.courses.filter((c) => !request.skipped.includes(c.key));
  const fresh = selected.filter((c) => !c.exists).length;
  const lessons = selected.reduce((n, c) => n + c.lessons.length, 0);
  const changes = preview.courses.reduce((n, c) => n + c.exceptions.length, 0);
  const toggle = (key: string) =>
    change({
      skipped: request.skipped.includes(key) ? request.skipped.filter((k) => k !== key) : [...request.skipped, key],
    });

  return (
    <Dialog
      title={tr("Імпорт розкладу")}
      subtitle={tr("Файл з особистого кабінету університету (.xlsx)")}
      width={820}
      onClose={() => onClose()}
      footer={
        !ready ? (
          <>
            <div className="grow secondary">
              {specialized
                ? tr("Вибери підгрупу: від неї залежать дні й години занять")
                : tr("Вибери спеціалізацію, і Lumenis покаже саме твої предмети")}
            </div>
            <button className="button primary" disabled>
              {tr("Імпортувати")}
            </button>
          </>
        ) : (
          <>
            <div className="grow">
              <div>{fresh ? tr("Створити плитки предметів автоматично?") : tr("Усі вибрані предмети вже є")}</div>
              <div className="muted small">{tr("Календар: {0}", summaryText(summary))}</div>
            </div>
            {fresh > 0 && (
              <button className="button" disabled={busy} onClick={() => apply(false)}>
                {tr("Я створю сам")}
              </button>
            )}
            <button className="button primary" disabled={busy || selected.length === 0} onClick={() => apply(true)}>
              {fresh ? tr("Так, створити {0}", subjectsCount(fresh)) : tr("Імпортувати")}
            </button>
          </>
        )
      }
    >
      <div className="section-title" style={{ margin: 0 }}>
        <div className="grow">
          <div className="ellipsis">{preview.file_name}</div>
          <div className="muted small">
            {preview.title}
            {preview.first_date && ` · ${full(preview.first_date)} – ${full(preview.last_date!)}`}
          </div>
        </div>
        <button className="link" onClick={chooseAnother}>
          {tr("Інший файл")}
        </button>
      </div>

      <div className="import-grid">
        <label htmlFor="specialization" className="secondary">
          {tr("Спеціалізація")}
        </label>
        <select
          id="specialization"
          className="input"
          value={specialized ? profile.specialization : ""}
          onChange={(e) => pick(SPECIALIZATION, { ...profile, specialization: e.target.value })}
        >
          {!specialized && (
            <option value="" disabled>
              {tr("Вибери свою")}
            </option>
          )}
          {preview.specializations.map((s) => (
            <option key={s.id} value={s.id}>
              {s.label}
            </option>
          ))}
        </select>
        {first && guess && profile.specialization === guess && (
          <span className="hint muted small">
            {tr("Визначено за твоїми курсами на платформі. Зміни, якщо це не вона.")}
          </span>
        )}
        {specialized &&
          preview.subgroups.map((g) => (
            <Fragment key={g.subject}>
              <label htmlFor={g.subject} className="secondary">
                {g.name}
              </label>
              <select
                id={g.subject}
                className="input"
                value={chosen(g.subject, g.options) ? profile.subgroups[g.subject] : ""}
                onChange={(e) =>
                  pick(g.subject, { ...profile, subgroups: { ...profile.subgroups, [g.subject]: e.target.value } })
                }
              >
                {!chosen(g.subject, g.options) && (
                  <option value="" disabled>
                    {tr("Вибери підгрупу")}
                  </option>
                )}
                {g.options.map((n) => (
                  <option key={n} value={n}>
                    gr.{n}
                  </option>
                ))}
              </select>
            </Fragment>
          ))}
        {ready && (
          <>
            <span className="secondary">{tr("Вибрано")}</span>
            <span>
              {subjectsCount(selected.length)} · {lessonsCount(lessons)}
            </span>
          </>
        )}
      </div>

      {specialized && (
        <>
          {preview.outside_semester > 0 && (
            <p className="notice warning">
              {tr(
                "{0} поза датами семестру «{1}». Перевір, чи це розклад саме для нього.",
                lessonsCount(preview.outside_semester),
                semester.name,
              )}
            </p>
          )}
          {preview.warnings.length > 0 && (
            <div className="notice">
              <div className="warning">
                {tr("Не все вдалося розібрати. Перевір ці місця й виправ події в календарі:")}
              </div>
              <ul className="small selectable">
                {preview.warnings.map((w, i) => (
                  <li key={i}>
                    <span className="muted">{w.cell}</span> {translate(w.text)}
                  </li>
                ))}
              </ul>
            </div>
          )}

          <table className="import-table">
            <thead>
              <tr>
                <th />
                <th>{tr("Предмет")}</th>
                <th>{tr("Тип")}</th>
                <th>{tr("Викладач")}</th>
                <th>{tr("Дат")}</th>
              </tr>
            </thead>
            <tbody>
              {preview.courses.map((c) => (
                <tr key={c.key} className={request.skipped.includes(c.key) ? "off" : undefined}>
                  <td>
                    <input
                      type="checkbox"
                      aria-label={`${c.name}, ${kindName(c.kind).title}`}
                      checked={!request.skipped.includes(c.key)}
                      onChange={() => toggle(c.key)}
                    />
                  </td>
                  <td>
                    {c.name} <span className="muted small">{remarks(c)}</span>
                    {showChanges &&
                      [...c.exceptions, ...c.notes].map((line) => (
                        <div key={line} className="warning small">
                          {translate(line)}
                        </div>
                      ))}
                  </td>
                  <td className="secondary">{kindName(c.kind).title}</td>
                  <td className="secondary">{c.teacher}</td>
                  <td>{c.lessons.length}</td>
                </tr>
              ))}
            </tbody>
          </table>
          <div className="section-title" style={{ margin: 0 }}>
            <span className="muted small">{preview.extras.join(" ")}</span>
            {changes > 0 && (
              <button className="link" style={{ whiteSpace: "nowrap" }} onClick={() => setShowChanges(!showChanges)}>
                {showChanges ? tr("Сховати") : tr("Показати")}{" "}
                {plural(changes, "зміну часу", "зміни часу", "змін часу")}
              </button>
            )}
          </div>
        </>
      )}
      {error && <p className="error">{error}</p>}
    </Dialog>
  );
}
