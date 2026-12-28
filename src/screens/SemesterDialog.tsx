import { useState } from "react";
import { api, type Semester, type SemesterInput } from "../lib/api";
import { full } from "../lib/dates";
import { Field, FormDialog } from "../ui";
import { DateField } from "../ui/DateField";
import { tr } from "../lib/i18n";

/** Пропонує семестр, який зараз іде: жовтень–лютий або лютий–червень. */
function suggestion(): SemesterInput {
  const now = new Date();
  const [year, month] = [now.getFullYear(), now.getMonth() + 1];
  if (month >= 3 && month <= 6) {
    return {
      name: tr("Літній семестр {0}", year),
      program: "",
      start_date: `${year}-02-16`,
      end_date: `${year}-06-30`,
    };
  }
  const first = month <= 2 ? year - 1 : year;
  return {
    name: tr("Осінній семестр {0}", first),
    program: "",
    start_date: `${first}-10-01`,
    end_date: `${first + 1}-02-15`,
  };
}

export function SemesterDialog(props: {
  semester?: Semester;
  onSaved: () => Promise<void>;
  onClose: () => void;
}) {
  const { semester } = props;
  const [form, setForm] = useState<SemesterInput>(() => {
    if (!semester) return suggestion();
    const { name, program, start_date, end_date } = semester;
    return { name, program, start_date, end_date };
  });
  const set = (change: Partial<SemesterInput>) => setForm((f) => ({ ...f, ...change }));

  return (
    <FormDialog
      title={semester ? tr("Семестр") : tr("Новий семестр")}
      subtitle={semester && `${full(semester.start_date)} – ${full(semester.end_date)}`}
      submit={semester ? tr("Зберегти") : tr("Створити")}
      onClose={props.onClose}
      onSave={async () => {
        await (semester ? api.updateSemester(semester.id, form) : api.createSemester(form));
        await props.onSaved();
      }}
      onDelete={
        semester &&
        (async () => {
          await api.deleteSemester(semester.id);
          await props.onSaved();
        })
      }
      deleteWarning={tr("Видалити семестр з усіма предметами, подіями й завданнями? Теми, нотатки й файли перейдуть у папку «Видалене».")}
    >
      <Field label={tr("Назва")}>
        <input className="input" value={form.name} onChange={(e) => set({ name: e.target.value })} />
      </Field>
      <Field label={tr("Напрям")}>
        <input
          className="input"
          placeholder={tr("Наприклад, Informatyka")}
          value={form.program}
          onChange={(e) => set({ program: e.target.value })}
        />
      </Field>
      <div className="columns">
        <DateField
          label={tr("Початок")}
          required
          value={form.start_date}
          onChange={(date) => set({ start_date: date ?? "" })}
        />
        <DateField
          label={tr("Кінець")}
          required
          value={form.end_date}
          onChange={(date) => set({ end_date: date ?? "" })}
        />
      </div>
    </FormDialog>
  );
}
