import { FilePlus2, Trash2 } from "lucide-react";
import type { EditorView } from "@codemirror/view";
import { useEffect, useRef, useState } from "react";
import { insertLines } from "../editor/commands";
import { Editor } from "../editor/Editor";
import { api, type Note, type NoteInput, type Subject } from "../lib/api";
import { ago } from "../lib/dates";
import { useFileDrop } from "../lib/drop";
import { pickFiles } from "../lib/files";
import { subjectLabel } from "../lib/labels";
import { useLinks } from "../lib/links";
import { noteSource, savePages, usePage } from "../lib/page";
import { useAction, useApp, useNotes } from "../lib/state";
import { Dialog, Empty, PageHeader, TitleInput } from "../ui";
import { tr } from "../lib/i18n";

const FRESH = tr("Нова нотатка");
const STATUS = { saved: tr("Збережено"), saving: tr("Зберігаю…"), failed: tr("Не збережено") };
/** Скільки тегів показувати над списком: найуживаніші перші. */
const TAGS = 12;

export function NotesScreen({ note }: { note?: number }) {
  const { go } = useApp();
  const open = (id?: number, replace?: boolean) => go({ screen: "notes", note: id }, replace);
  const create = useCreate(open);
  return (
    <div className="page">
      <PageHeader title={tr("Нотатки")}>
        <button className="button primary" onClick={() => create(null, [])}>
          {tr("+ Нова нотатка")}
        </button>
      </PageHeader>
      <NotesView note={note} onOpen={open} />
    </div>
  );
}

function useCreate(onOpen: (id: number) => void) {
  const { semester } = useApp();
  const act = useAction();
  return (subject: number | null, tags: string[]) =>
    act(async () => {
      const id = await api.createNote(semester.id, { title: FRESH, subject_id: subject, tags });
      onOpen(id);
    });
}

/** Відкрита нотатка ліворуч і список праворуч. З `subject` — лише нотатки цього предмета. */
export function NotesView(props: { subject?: Subject; note?: number; onOpen: (id?: number, replace?: boolean) => void }) {
  const { subject, onOpen } = props;
  const { semester, semesters } = useApp();
  const create = useCreate(onOpen);
  const [query, setQuery] = useState("");
  const [search, setSearch] = useState("");
  const [tag, setTag] = useState<string | null>(null);
  const [term, setTerm] = useState<number | null>(semester.id);
  /** "" — усі предмети, "none" — без предмета. */
  const [owner, setOwner] = useState("none");

  useEffect(() => {
    const timer = window.setTimeout(() => setSearch(query), 150);
    return () => clearTimeout(timer);
  }, [query]);

  const all = useNotes();
  const found = useNotes(search);
  // Нотатку предмета, відкриту за посиланням чи з пошуку, теж має бути видно у списку.
  const loaded = !!all;
  useEffect(() => {
    const opened = all?.find((n) => n.id === props.note)?.subject_id;
    if (opened) setOwner((now) => (now === "" || now === String(opened) ? now : ""));
  }, [props.note, loaded]);
  // Поки пошук виконується, список лишається попереднім.
  const last = useRef<Note[]>([]);
  if (found) last.current = found;
  if (!all) return null;

  const inScope = (n: Note) =>
    subject
      ? n.subject_id === subject.id
      : (term === null || n.semester_id === term) &&
        (owner === "" || (owner === "none" ? n.subject_id === null : n.subject_id === Number(owner)));
  const scope = all.filter(inScope);
  const shown = last.current.filter((n) => inScope(n) && (!tag || n.tags.includes(tag)));
  const selected = all.find((n) => n.id === props.note) ?? scope[0];

  const uses = new Map<string, number>();
  for (const t of scope.flatMap((n) => n.tags)) uses.set(t, (uses.get(t) ?? 0) + 1);
  const tags = [...uses].sort((a, b) => b[1] - a[1]).map(([t]) => t).slice(0, TAGS);
  if (tag && !tags.includes(tag)) tags.push(tag);

  const owners = new Map(
    all
      .filter((n) => n.subject_id && (term === null || n.semester_id === term))
      .map((n) => [n.subject_id!, subjectLabel(n.subject, n.subject_kind)]),
  );

  if (!all.some((n) => (subject ? n.subject_id === subject.id : true)) && !selected) {
    return (
      <Empty
        title={tr("Нотаток ще немає")}
        text={tr("Нотатка — це окремий файл .md: конспект, шпаргалка чи ідея. Її можна відкрити і в Obsidian.")}
      >
        <button className="button primary" onClick={() => create(subject?.id ?? null, [])}>
          {tr("+ Нова нотатка")}
        </button>
      </Empty>
    );
  }

  return (
    <div className="notes">
      {selected ? (
        <NoteEditor key={selected.id} note={selected} within={subject} onOpen={onOpen} />
      ) : (
        <p className="muted">{tr("Тут нотаток немає. Зміни фільтр або створи нову.")}</p>
      )}
      <aside>
        {subject && (
          <button className="button primary wide" onClick={() => create(subject.id, [])}>
            {tr("+ Нова нотатка")}
          </button>
        )}
        <input
          className="input"
          type="search"
          placeholder={tr("Пошук у нотатках")}
          value={query}
          onChange={(e) => setQuery(e.target.value)}
        />
        {!subject && (
          <div className="pair">
            <select
              className="input"
              aria-label={tr("Семестр")}
              value={term ?? ""}
              onChange={(e) => {
                setTerm(e.target.value ? Number(e.target.value) : null);
                setOwner("");
              }}
            >
              <option value="">{tr("Усі семестри")}</option>
              {semesters.map((s) => (
                <option key={s.id} value={s.id}>
                  {s.name}
                </option>
              ))}
            </select>
            <select className="input" aria-label={tr("Предмет")} value={owner} onChange={(e) => setOwner(e.target.value)}>
              <option value="">{tr("Усі предмети")}</option>
              <option value="none">{tr("Без предмета")}</option>
              {[...owners].map(([id, name]) => (
                <option key={id} value={id}>
                  {name}
                </option>
              ))}
            </select>
          </div>
        )}
        {tags.length > 0 && (
          <div className="tags">
            <button aria-pressed={!tag} onClick={() => setTag(null)}>
              {tr("Усі")}
            </button>
            {tags.map((t) => (
              <button key={t} aria-pressed={t === tag} onClick={() => setTag(t === tag ? null : t)}>
                #{t}
              </button>
            ))}
          </div>
        )}
        {shown.length === 0 && <p className="muted">{tr("Нічого не знайдено.")}</p>}
        <ul className="note-list">
          {shown.map((n) => (
            <li key={n.id}>
              <button aria-current={n.id === selected?.id} onClick={() => onOpen(n.id)}>
                <strong className="ellipsis">{n.title}</strong>
                <span className="muted small ellipsis">
                  {!subject && `${subjectLabel(n.subject, n.subject_kind)} · `}
                  {ago(n.updated_at)}
                </span>
                <span className={n.missing ? "warning small" : "secondary small ellipsis"}>
                  {n.missing ? tr("Файл зник з диска") : n.excerpt}
                </span>
                {n.tags.length > 0 && (
                  <span className="muted small ellipsis">{n.tags.map((t) => `#${t}`).join(" ")}</span>
                )}
              </button>
            </li>
          ))}
        </ul>
      </aside>
    </div>
  );
}

function NoteEditor(props: { note: Note; within?: Subject; onOpen: (id?: number, replace?: boolean) => void }) {
  const { note, within, onOpen } = props;
  const { semester, subjects, notify, go } = useApp();
  const act = useAction();
  const { content, status, change } = usePage(noteSource(note.id));
  const [deleting, setDeleting] = useState(false);
  const editor = useRef<EditorView>(null);
  const links = useLinks({ semester: note.semester_id, subject: note.subject_id }, (id, subject) =>
    within && subject !== within.id ? go({ screen: "notes", note: id }) : onOpen(id),
  );

  // Незбережений текст дописуємо раніше, ніж файл змінить назву чи місце.
  const update = (input: Partial<NoteInput>) =>
    act(async () => {
      await savePages();
      const { title, subject_id, tags } = note;
      await api.updateNote(note.id, { title, subject_id, tags, ...input });
      if (within && input.subject_id !== undefined && input.subject_id !== within.id) {
        go({ screen: "notes", note: note.id });
      }
    });
  const attach = async (paths: string[]) => {
    if (!paths.length) return;
    try {
      const names = await api.attach(paths);
      if (editor.current) insertLines(editor.current, names.map((name) => `![[${name}]]`));
    } catch (e) {
      notify(String(e));
    }
  };
  useFileDrop((zone, paths) => {
    if (zone === "note") attach(paths);
  });

  if (!content) return <div />;
  return (
    <div className="note" data-drop="note">
      <Editor
        key={content.version}
        text={content.text}
        label={tr("Текст нотатки")}
        placeholder={tr("Почни писати. [[ вставить посилання на іншу нотатку або тему.")}
        links={links}
        handle={editor}
        onChange={change}
        title={
          <>
            <TitleInput
              value={note.title}
              label={tr("Назва нотатки")}
              fresh={note.title === FRESH}
              onSave={(title) => update({ title })}
            />
            <div className="note-meta">
              {note.semester_id === semester.id ? (
                <select
                  className="input"
                  aria-label={tr("Предмет нотатки")}
                  value={note.subject_id ?? ""}
                  onChange={(e) => update({ subject_id: e.target.value ? Number(e.target.value) : null })}
                >
                  <option value="">{tr("Без предмета")}</option>
                  {subjects.map((s) => (
                    <option key={s.id} value={s.id}>
                      {subjectLabel(s.name, s.kind)}
                    </option>
                  ))}
                </select>
              ) : (
                <span className="secondary">{subjectLabel(note.subject, note.subject_kind)}</span>
              )}
              <TagsInput tags={note.tags} onSave={(tags) => update({ tags })} />
            </div>
          </>
        }
        tools={
          <>
            <span className={status === "failed" ? "error small" : "muted small"} role="status">
              {STATUS[status]}
            </span>
            <button
              title={tr("Вставити файл або зображення")}
              aria-label={tr("Вставити файл")}
              onClick={async () => {
                try {
                  await attach(await pickFiles(tr("Вставити в нотатку")));
                } catch (e) {
                  notify(String(e));
                }
              }}
            >
              <FilePlus2 size={16} />
            </button>
            <button title={tr("Видалити нотатку")} aria-label={tr("Видалити нотатку")} onClick={() => setDeleting(true)}>
              <Trash2 size={16} />
            </button>
          </>
        }
      />
      {deleting && (
        <Dialog
          title={tr("Видалити нотатку?")}
          onClose={() => setDeleting(false)}
          footer={
            <>
              <button className="button" onClick={() => setDeleting(false)}>
                {tr("Скасувати")}
              </button>
              <button
                className="button danger"
                onClick={() =>
                  act(async () => {
                    await savePages();
                    await api.deleteNote(note.id);
                    notify(tr("«{0}» перенесено в папку «Видалене».", note.title));
                    onOpen(undefined, true);
                  })
                }
              >
                {tr("Видалити")}
              </button>
            </>
          }
        >
          <p className="secondary">{tr("Файл «{0}.md» перейде в папку «Видалене», звідки його можна повернути.", note.file)}</p>
        </Dialog>
      )}
    </div>
  );
}

function TagsInput({ tags, onSave }: { tags: string[]; onSave: (tags: string[]) => void }) {
  const shown = tags.map((t) => `#${t}`).join(" ");
  const [text, setText] = useState(shown);
  useEffect(() => setText(shown), [shown]);
  const save = () => {
    const next = text.split(/[\s,#]+/).filter(Boolean);
    if (next.join(" ") !== tags.join(" ")) onSave(next);
    else setText(shown);
  };
  return (
    <input
      className="input"
      aria-label={tr("Теги")}
      placeholder={tr("#теги через пробіл")}
      value={text}
      onChange={(e) => setText(e.target.value)}
      onBlur={save}
      onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
    />
  );
}
