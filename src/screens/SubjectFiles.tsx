import { Download } from "lucide-react";
import { useState } from "react";
import { api, type FileRef, type FileSource, type Subject, type SubjectFile } from "../lib/api";
import { pickFolder } from "../lib/files";
import { filesCount } from "../lib/labels";
import { useApp, useSubjectFiles } from "../lib/state";
import { FileTile, SaveFile } from "../ui/FileTile";
import { tr, translate } from "../lib/i18n";

const SOURCES: [FileSource, string][] = [
  ["material", tr("Матеріали")],
  ["work", tr("Виконані завдання")],
  ["task", tr("Умови завдань")],
  ["note", tr("З нотаток")],
];
/** Скільки плиток показувати, доки не попросять усі. */
const SHOWN = 12;

/** Усі файли предмета: з тем, завдань і нотаток. Файли теми `current` ідуть першими. */
export function SubjectFiles({ subject, current }: { subject: Subject; current?: number }) {
  const { notify } = useApp();
  const files = useSubjectFiles(subject.id);
  const [source, setSource] = useState<FileSource | null>(null);
  const [all, setAll] = useState(false);
  const [saving, setSaving] = useState(false);
  if (!files.length) return null;

  const present = SOURCES.filter(([id]) => files.some((f) => f.source === id));
  const chosen = present.some(([id]) => id === source) ? source : null;
  const found = files.filter((f) => !chosen || f.source === chosen);
  const first = (f: SubjectFile) => Number(current !== undefined && f.topic_id === current);
  const sorted = [...found].sort((a, b) => first(b) - first(a));
  const shown = all ? sorted : sorted.slice(0, SHOWN);

  const saveAll = async () => {
    try {
      const target = await pickFolder(tr("Куди зберегти файли предмета"));
      if (!target) return;
      setSaving(true);
      const { folder, copied, missing } = await api.saveSubjectFiles(subject.id, target);
      notify(tr("Збережено {0} у «{1}».{2}", filesCount(copied), folder, missing ? tr(" Немає на диску: {0}.", missing) : ""));
    } catch (e) {
      notify(String(e));
    } finally {
      setSaving(false);
    }
  };

  return (
    <section className="subject-files">
      <div className="section-title">
        <h2>
          {tr("Файли предмета")} <span className="muted">{files.length}</span>
        </h2>
        {files.some((f) => !f.url && !f.missing) && (
          <button className="button" disabled={saving} onClick={saveAll}>
            <Download size={15} /> {saving ? tr("Зберігаю…") : tr("Зберегти всі файли як…")}
          </button>
        )}
      </div>
      {present.length > 1 && (
        <div className="tags">
          <button aria-pressed={!chosen} onClick={() => setSource(null)}>
            {tr("Усі")}
          </button>
          {present.map(([id, label]) => (
            <button key={id} aria-pressed={id === chosen} onClick={() => setSource(id === chosen ? null : id)}>
              {label} {files.filter((f) => f.source === id).length}
            </button>
          ))}
        </div>
      )}
      <ul className="file-tiles">
        {shown.map((f) => {
          const from: FileRef =
            f.source === "note"
              ? { kind: "note", name: f.name }
              : { kind: f.source === "task" ? "task" : "topic", id: f.id! };
          return (
            <FileTile
              key={`${f.source} ${f.id ?? f.name}`}
              file={f}
              from={from}
              place={translate(f.place)}
              actions={!f.url && !f.missing && <SaveFile name={f.name} from={from} />}
            />
          );
        })}
      </ul>
      {found.length > SHOWN && (
        <button className="link small more" aria-expanded={all} onClick={() => setAll(!all)}>
          {all ? tr("Згорнути") : tr("Показати всі {0}", filesCount(found.length))}
        </button>
      )}
    </section>
  );
}
