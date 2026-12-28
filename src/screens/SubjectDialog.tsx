import { useState } from "react";
import { api, type Kind, type Subject, type SubjectInput } from "../lib/api";
import { kindName, lessonsCount, SUBJECT_KINDS } from "../lib/labels";
import { useApp } from "../lib/state";
import { Field, FormDialog } from "../ui";
import { tr } from "../lib/i18n";

const COLORS = Array.from({ length: 12 }, (_, i) => i + 1);

export function SubjectDialog({ subject, onClose }: { subject?: Subject; onClose: () => void }) {
  const { semester, refresh } = useApp();
  const [form, setForm] = useState<SubjectInput>(
    subject ?? { name: "", kind: "lecture", teacher: "", color: null, url: "", meeting_url: "", pinned: false },
  );
  const set = (change: Partial<SubjectInput>) => setForm((f) => ({ ...f, ...change }));

  return (
    <FormDialog
      title={subject ? tr("Предмет") : tr("Новий предмет")}
      subtitle={subject ? tr("{0} у календарі", lessonsCount(subject.event_count)) : undefined}
      submit={subject ? tr("Зберегти") : tr("Створити")}
      onClose={onClose}
      onSave={async () => {
        await (subject ? api.updateSubject(subject.id, form) : api.createSubject(semester.id, form));
        await refresh();
      }}
      onDelete={
        subject &&
        (async () => {
          await api.deleteSubject(subject.id);
          await refresh();
        })
      }
      deleteWarning={
        subject?.event_count
          ? tr(
              "Видалити предмет, {0} з календаря і всі завдання? Теми, нотатки й файли перейдуть у папку «Видалене».",
              lessonsCount(subject.event_count),
            )
          : tr("Видалити предмет і всі завдання? Теми, нотатки й файли перейдуть у папку «Видалене».")
      }
    >
      <Field label={tr("Назва")}>
        <input className="input" value={form.name} onChange={(e) => set({ name: e.target.value })} />
      </Field>
      <div className="columns">
        <Field label={tr("Тип заняття")}>
          <select className="input" value={form.kind} onChange={(e) => set({ kind: e.target.value as Kind })}>
            {SUBJECT_KINDS.map((k) => (
              <option key={k} value={k}>
                {kindName(k).title}
              </option>
            ))}
          </select>
        </Field>
        <Field label={tr("Викладач")}>
          <input className="input" value={form.teacher} onChange={(e) => set({ teacher: e.target.value })} />
        </Field>
      </div>
      <Field label={tr("Посилання на сторінку предмета в кабінеті")}>
        <input
          className="input"
          type="url"
          placeholder="https://"
          value={form.url}
          onChange={(e) => set({ url: e.target.value })}
        />
      </Field>
      <Field label={tr("Посилання на онлайн-заняття (Teams, Zoom), якщо постійне")}>
        <input
          className="input"
          placeholder="https://"
          value={form.meeting_url}
          onChange={(e) => set({ meeting_url: e.target.value })}
        />
      </Field>
      <div className="field">
        <span>{tr("Колір")}</span>
        <div className="colors">
          {COLORS.map((c) => (
            <button
              key={c}
              type="button"
              data-color={c}
              aria-label={tr("Колір {0}", c)}
              aria-pressed={form.color === c}
              onClick={() => set({ color: c })}
            />
          ))}
        </div>
      </div>
      <label className="check">
        <input type="checkbox" checked={form.pinned} onChange={(e) => set({ pinned: e.target.checked })} />
        {tr("Закріпити вгорі списку")}
      </label>
    </FormDialog>
  );
}
