import { autocompletion, type CompletionContext, type CompletionResult } from "@codemirror/autocomplete";
import type { Extension } from "@codemirror/state";
import type { EditorView } from "@codemirror/view";
import type { LinkTarget } from "../lib/api";
import { subjectLabel } from "../lib/labels";
import { tr } from "../lib/i18n";

/** Після `[[` пропонує нотатки й теми. */
export function completeLinks(targets: () => LinkTarget[]): Extension {
  const source = (context: CompletionContext): CompletionResult | null => {
    const typed = context.matchBefore(/\[\[[^[\]\n|]*$/);
    // `![[` вставляє файл, а не посилання.
    if (!typed || context.state.sliceDoc(typed.from - 1, typed.from) === "!") return null;
    return {
      from: typed.from + 2,
      options: targets().map((t) => ({
        label: t.title,
        detail: `${t.topic_id ? tr("тема") : tr("нотатка")} · ${subjectLabel(t.subject, t.subject_kind)}`,
        apply: (view: EditorView, _: unknown, from: number, to: number) => {
          // Файл називається інакше, якщо в назві є знаки, заборонені для файлів.
          const link = t.file === t.title ? t.file : `${t.file}|${t.title}`;
          const closed = view.state.sliceDoc(to, to + 2) === "]]";
          view.dispatch({
            changes: { from, to, insert: closed ? link : `${link}]]` },
            selection: { anchor: from + link.length + 2 },
            userEvent: "input.complete",
          });
        },
      })),
      validFor: /^[^[\]\n|]*$/,
    };
  };
  return autocompletion({ override: [source], icons: false });
}
