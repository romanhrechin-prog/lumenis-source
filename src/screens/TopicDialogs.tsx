import { useEffect, useState } from "react";
import { findSection, SECTIONS, sectionTitle, splitSections } from "../editor/sections";
import { api, type Topic, type TopicInput } from "../lib/api";
import { savePages } from "../lib/page";
import { useApp } from "../lib/state";
import { Field, FormDialog } from "../ui";
import { DateField } from "../ui/DateField";
import { tr } from "../lib/i18n";

/** Для нової теми `date` — день останнього заняття. */
export function TopicDialog(props: {
  topic?: Topic;
  subject: number;
  date?: string | null;
  onCreated?: (id: number) => void;
  onDeleted?: () => void;
  onClose: () => void;
}) {
  const { topic } = props;
  const { refresh } = useApp();
  const [form, setForm] = useState<TopicInput>(topic ?? { number: null, title: "", date: props.date ?? null });
  const set = (change: Partial<TopicInput>) => setForm((f) => ({ ...f, ...change }));

  return (
    <FormDialog
      title={topic ? tr("Тема") : tr("Нова тема")}
      subtitle={topic ? undefined : tr("Сторінка створиться з шаблону: конспект, матеріали, завдання")}
      submit={topic ? tr("Зберегти") : tr("Створити")}
      onClose={props.onClose}
      onSave={async () => {
        if (topic) {
          await api.updateTopic(topic.id, form);
          await refresh();
        } else {
          const id = await api.createTopic(props.subject, form);
          await refresh();
          props.onCreated?.(id);
        }
      }}
      onDelete={
        topic &&
        (async () => {
          await savePages();
          await api.deleteTopic(topic.id);
          props.onDeleted?.();
          await refresh();
        })
      }
      deleteWarning={tr("Видалити тему? Її папка перейде у «Видалене», а завдання залишаться без теми, у вкладці «Огляд».")}
    >
      <Field label={tr("Назва теми")}>
        <input className="input" value={form.title} onChange={(e) => set({ title: e.target.value })} />
      </Field>
      <div className="columns">
        <DateField label={tr("Дата заняття")} value={form.date} onChange={(date) => set({ date })} />
        <Field label={tr("Номер")}>
          <input
            className="input"
            type="number"
            min={1}
            max={999}
            placeholder={tr("наступний")}
            value={form.number ?? ""}
            onChange={(e) => set({ number: e.target.value ? Number(e.target.value) : null })}
          />
        </Field>
      </div>
    </FormDialog>
  );
}

export function LinkDialog(props: { topic: number; onClose: () => void }) {
  const { refresh } = useApp();
  const [url, setUrl] = useState("");
  const [name, setName] = useState("");
  return (
    <FormDialog
      title={tr("Посилання")}
      submit={tr("Додати")}
      onClose={props.onClose}
      onSave={async () => {
        await api.addLink(props.topic, url, name);
        await refresh();
      }}
    >
      <Field label={tr("Адреса")}>
        <input className="input" placeholder="https://" value={url} onChange={(e) => setUrl(e.target.value)} />
      </Field>
      <Field label={tr("Назва, якщо потрібна")}>
        <input className="input" value={name} onChange={(e) => setName(e.target.value)} />
      </Field>
    </FormDialog>
  );
}

/** Рядок у списку розділів. `text` — те, що стоїть у шаблоні під заголовком. */
interface TemplateSection {
  title: string;
  text: string;
  on: boolean;
  required?: boolean;
}

/** Розділи шаблону разом із відомими, яких у ньому немає: вони стоять на своїх звичних місцях. */
function templateSections(template: string): TemplateSection[] {
  const list: TemplateSection[] = [];
  for (const { title, text } of splitSections(template).sections) {
    const name = sectionTitle(title);
    if (!list.some((s) => s.title === name)) list.push({ title: name, text, on: true, required: findSection(title)?.required });
  }
  let place = 0;
  for (const section of SECTIONS) {
    const title = sectionTitle(section.uk);
    const found = list.findIndex((s) => s.title === title);
    if (found < 0) list.splice(place, 0, { title, text: section.block ? "" : "\n", on: false });
    place = (found < 0 ? place : found) + 1;
  }
  return list;
}

/** З яких розділів починається сторінка нової теми. */
export function TemplateDialog({ onClose }: { onClose: () => void }) {
  const { notify } = useApp();
  const [before, setBefore] = useState("");
  const [sections, setSections] = useState<TemplateSection[]>([]);
  const [own, setOwn] = useState("");
  useEffect(() => {
    api.template().then(
      (text) => {
        setBefore(splitSections(text).before);
        setSections(templateSections(text));
      },
      (e) => notify(String(e)),
    );
  }, [notify]);

  const turn = (title: string, on: boolean) =>
    setSections((all) => all.map((s) => (s.title === title ? { ...s, on } : s)));
  const withOwn = (all: TemplateSection[]) => {
    const title = sectionTitle(own.replace(/\s+/g, " ").trim());
    if (!title) return all;
    if (all.some((s) => s.title === title)) return all.map((s) => (s.title === title ? { ...s, on: true } : s));
    return [...all, { title, text: "\n", on: true }];
  };
  const add = () => {
    setSections(withOwn);
    setOwn("");
  };

  return (
    <FormDialog
      title={tr("Шаблон теми")}
      subtitle={tr("Діє на нові теми, уже створені не зміняться")}
      onClose={onClose}
      onSave={() => {
        // Назву могли ввести й одразу натиснути «Зберегти».
        const chosen = withOwn(sections).filter((s) => s.on);
        return api.saveTemplate([before, ...chosen.map((s) => `## ${s.title}\n${s.text}`)].join("\n"));
      }}
    >
      <ul className="template-sections">
        {sections.map((s) => (
          <li key={s.title}>
            <label className="check">
              <input
                type="checkbox"
                checked={s.on}
                disabled={s.required}
                onChange={(e) => turn(s.title, e.target.checked)}
              />
              <span className="grow">{s.title}</span>
              {s.required && <span className="muted small">{tr("завжди є")}</span>}
            </label>
          </li>
        ))}
      </ul>
      <div className="own-section">
        <input
          className="input"
          aria-label={tr("Назва свого розділу")}
          placeholder={tr("Свій розділ")}
          value={own}
          onChange={(e) => setOwn(e.target.value)}
          onKeyDown={(e) => {
            if (e.key !== "Enter") return;
            e.preventDefault();
            add();
          }}
        />
        <button type="button" className="button" disabled={!own.trim()} onClick={add}>
          {tr("Додати")}
        </button>
      </div>
    </FormDialog>
  );
}
