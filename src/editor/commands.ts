import { EditorSelection } from "@codemirror/state";
import type { EditorView } from "@codemirror/view";

/** Обгортає виділене (або місце курсора) розміткою; повторно — знімає її. */
export function wrap(view: EditorView, mark: string): boolean {
  view.dispatch(
    view.state.changeByRange(({ from, to }) => {
      const { doc } = view.state;
      const size = mark.length;
      if (doc.sliceString(from - size, from) === mark && doc.sliceString(to, to + size) === mark) {
        return {
          changes: [
            { from: from - size, to: from },
            { from: to, to: to + size },
          ],
          range: EditorSelection.range(from - size, to - size),
        };
      }
      return {
        changes: [
          { from, insert: mark },
          { from: to, insert: mark },
        ],
        range: EditorSelection.range(from + size, to + size),
      };
    }),
    { userEvent: "input" },
  );
  view.focus();
  return true;
}

const PREFIX = /^(#{1,6} |- \[[ xX]\] |- )/;

/** Робить рядки заголовком чи списком; повторно — звичайним текстом. */
export function prefix(view: EditorView, mark: string): boolean {
  const { state } = view;
  const { from, to } = state.selection.main;
  const changes = [];
  for (let n = state.doc.lineAt(from).number; n <= state.doc.lineAt(to).number; n++) {
    const line = state.doc.line(n);
    const old = PREFIX.exec(line.text)?.[0] ?? "";
    changes.push({ from: line.from, to: line.from + old.length, insert: old === mark ? "" : mark });
  }
  const set = state.changes(changes);
  view.dispatch({ changes: set, selection: state.selection.map(set, 1), userEvent: "input" });
  view.focus();
  return true;
}

/** Вставляє кожен рядок окремо на місце курсора. */
export function insertLines(view: EditorView, lines: string[]) {
  const { from, to } = view.state.selection.main;
  const line = view.state.doc.lineAt(from);
  const insert = (from > line.from ? "\n" : "") + lines.join("\n") + "\n";
  view.dispatch({ changes: { from, to, insert }, selection: { anchor: from + insert.length }, userEvent: "input" });
  view.focus();
}

/** Один рядок стає `кодом`, кілька — блоком коду. */
export function code(view: EditorView): boolean {
  const { from, to } = view.state.selection.main;
  const first = view.state.doc.lineAt(from);
  const last = view.state.doc.lineAt(to);
  if (first.number === last.number && first.length) return wrap(view, "`");
  view.dispatch({
    changes: [
      { from: first.from, insert: "```\n" },
      { from: last.to, insert: "\n```" },
    ],
    selection: { anchor: from + 4, head: to + 4 },
    userEvent: "input",
  });
  view.focus();
  return true;
}
