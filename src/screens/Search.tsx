import { BookOpen, Calendar, CheckSquare, FileText, ListTree, Search } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { api, type Hit, type HitKind } from "../lib/api";
import { short } from "../lib/dates";
import { kindName, subjectLabel } from "../lib/labels";
import { useLeave } from "../lib/motion";
import { type Route, useApp } from "../lib/state";
import { tr } from "../lib/i18n";

const GROUPS: Record<HitKind, { title: string; Icon: typeof Search }> = {
  subject: { title: tr("Предмети"), Icon: BookOpen },
  topic: { title: tr("Теми"), Icon: ListTree },
  task: { title: tr("Завдання"), Icon: CheckSquare },
  note: { title: tr("Нотатки"), Icon: FileText },
  event: { title: tr("Події"), Icon: Calendar },
};

function route(hit: Hit): Route {
  const subject = hit.subject_id ?? undefined;
  switch (hit.kind) {
    case "subject":
      return { screen: "subjects", subject };
    case "topic":
      return { screen: "subjects", subject, tab: "topics", topic: hit.id };
    case "task":
      return { screen: "subjects", subject, tab: "topics", task: hit.id };
    case "note":
      return { screen: "notes", note: hit.id };
    case "event":
      return { screen: "calendar", date: hit.date!, event: hit.id };
  }
}

function details(hit: Hit): string {
  const kind = hit.subject_kind;
  switch (hit.kind) {
    case "subject":
      return [kindName(kind!).title, hit.excerpt].filter(Boolean).join(" · ");
    case "event":
      return [kindName(kind!).short, short(hit.date!), hit.excerpt].filter(Boolean).join(" · ");
    case "task":
      return [subjectLabel(hit.subject, kind), hit.date && tr("до {0}", short(hit.date)), hit.excerpt]
        .filter(Boolean)
        .join(" · ");
    default:
      return [subjectLabel(hit.subject, kind), hit.excerpt].filter(Boolean).join(" · ");
  }
}

/** Пошук за всім застосунком. Ctrl+K, стрілки, Enter. */
export function SearchDialog({ onClose }: { onClose: () => void }) {
  const { semester, semesters, visit, notify } = useApp();
  const [query, setQuery] = useState("");
  const [result, setResult] = useState<{ query: string; hits: Hit[] }>({ query: "", hits: [] });
  const [active, setActive] = useState(0);
  const dialog = useRef<HTMLDialogElement>(null);
  const { hits } = result;
  useLeave(dialog, { opacity: 0, scale: 0.98 });

  useEffect(() => {
    if (!dialog.current!.open) dialog.current!.showModal();
  }, []);
  useEffect(() => {
    let current = true;
    const timer = window.setTimeout(() => {
      api.search(query).then(
        (hits) => {
          if (!current) return;
          setResult({ query, hits });
          setActive(0);
        },
        (e) => notify(String(e)),
      );
    }, 120);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [query, notify]);
  useEffect(() => {
    dialog.current?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" });
  }, [active]);

  const open = (hit: Hit) => {
    onClose();
    visit(hit.semester_id, route(hit)).catch((e) => notify(String(e)));
  };
  const keys = (e: React.KeyboardEvent) => {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (hits.length) setActive((active + (e.key === "ArrowDown" ? 1 : hits.length - 1)) % hits.length);
      // Enter одразу після набору не повинен відкрити результат попереднього запиту.
    } else if (e.key === "Enter" && result.query === query && hits[active]) {
      e.preventDefault();
      open(hits[active]);
    }
  };

  return (
    <dialog
      ref={dialog}
      className="search"
      aria-label={tr("Пошук")}
      onCancel={(e) => {
        e.preventDefault();
        onClose();
      }}
      onMouseDown={(e) => e.target === e.currentTarget && onClose()}
    >
      <label className="search-field">
        <Search size={18} />
        <input
          autoFocus
          aria-label={tr("Що шукати")}
          placeholder={tr("Предмети, теми, завдання, нотатки, події")}
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={keys}
        />
      </label>
      {result.query.trim() && (
        <div className="search-results" role="listbox">
          {hits.length === 0 && <p className="muted">{tr("Нічого не знайдено.")}</p>}
          {hits.map((hit, i) => {
            const { title, Icon } = GROUPS[hit.kind];
            return (
              <div key={`${hit.kind}${hit.id}`}>
                {hits[i - 1]?.kind !== hit.kind && <p className="muted small group">{title}</p>}
                <button
                  role="option"
                  aria-selected={i === active}
                  data-color={hit.color ?? 0}
                  onMouseMove={() => i !== active && setActive(i)}
                  onClick={() => open(hit)}
                >
                  <Icon size={16} />
                  <span className="grow">
                    <div className="ellipsis">{hit.title}</div>
                    <div className="muted small ellipsis">
                      {hit.semester_id !== semester.id &&
                        `${semesters.find((s) => s.id === hit.semester_id)?.name} · `}
                      {details(hit)}
                    </div>
                  </span>
                </button>
              </div>
            );
          })}
        </div>
      )}
    </dialog>
  );
}
