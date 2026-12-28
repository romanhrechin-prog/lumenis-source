import { useState } from "react";
import { api, type CalendarEvent, type EventInput, type Kind } from "../lib/api";
import { kindName, EVENT_KINDS } from "../lib/labels";
import { useApp } from "../lib/state";
import { Field, FormDialog } from "../ui";
import { DateField } from "../ui/DateField";
import { tr } from "../lib/i18n";

export function EventDialog(props: { event?: CalendarEvent; date: string; onClose: () => void }) {
  const { event } = props;
  const { semester, subjects, refresh } = useApp();
  const [form, setForm] = useState<EventInput>(
    event ?? {
      subject_id: null,
      title: "",
      kind: "own",
      date: props.date,
      start: "10:00",
      end: "11:30",
      room: "",
      online: false,
      teacher: "",
      note: "",
    },
  );
  const set = (change: Partial<EventInput>) => setForm((f) => ({ ...f, ...change }));

  return (
    <FormDialog
      title={event ? tr("Подія") : tr("Нова подія")}
      subtitle={event?.imported ? tr("Після зміни повторний імпорт не перезапише це заняття") : undefined}
      submit={event ? tr("Зберегти") : tr("Створити")}
      onClose={props.onClose}
      onSave={async () => {
        await (event ? api.updateEvent(event.id, form) : api.createEvent(semester.id, form));
        await refresh();
      }}
      onDelete={
        event &&
        (async () => {
          await api.deleteEvent(event.id);
          await refresh();
        })
      }
      deleteWarning={event?.imported ? tr("Видалити заняття? Повторний імпорт поверне його.") : tr("Видалити подію?")}
    >
      <Field label={tr("Назва")}>
        <input className="input" value={form.title} onChange={(e) => set({ title: e.target.value })} />
      </Field>
      <div className="columns">
        <Field label={tr("Предмет")}>
          <select
            className="input"
            value={form.subject_id ?? ""}
            onChange={(e) => set({ subject_id: e.target.value ? Number(e.target.value) : null })}
          >
            <option value="">{tr("Без предмета")}</option>
            {subjects.map((s) => (
              <option key={s.id} value={s.id}>
                {s.name} · {kindName(s.kind).short}
              </option>
            ))}
          </select>
        </Field>
        <Field label={tr("Тип")}>
          <select className="input" value={form.kind} onChange={(e) => set({ kind: e.target.value as Kind })}>
            {EVENT_KINDS.map((k) => (
              <option key={k} value={k}>
                {kindName(k).title}
              </option>
            ))}
          </select>
        </Field>
      </div>
      <div className="columns">
        <DateField label={tr("Дата")} required value={form.date} onChange={(date) => set({ date: date ?? "" })} />
        <Field label={tr("Початок")}>
          <input
            className="input"
            placeholder="10:00"
            value={form.start}
            onChange={(e) => set({ start: e.target.value })}
          />
        </Field>
        <Field label={tr("Кінець")}>
          <input
            className="input"
            placeholder="11:30"
            value={form.end}
            onChange={(e) => set({ end: e.target.value })}
          />
        </Field>
      </div>
      <div className="columns">
        <Field label={tr("Аудиторія")}>
          <input
            className="input"
            disabled={form.online}
            value={form.online ? "" : form.room}
            onChange={(e) => set({ room: e.target.value })}
          />
        </Field>
        <Field label={tr("Викладач")}>
          <input className="input" value={form.teacher} onChange={(e) => set({ teacher: e.target.value })} />
        </Field>
      </div>
      <label className="check">
        <input type="checkbox" checked={form.online} onChange={(e) => set({ online: e.target.checked })} />
        {tr("Онлайн")}
      </label>
      <Field label={tr("Примітка")}>
        <textarea className="input" value={form.note} onChange={(e) => set({ note: e.target.value })} />
      </Field>
    </FormDialog>
  );
}
