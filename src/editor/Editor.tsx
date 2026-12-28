import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { markdown, markdownLanguage } from "@codemirror/lang-markdown";
import { EditorState } from "@codemirror/state";
import { EditorView, keymap, placeholder } from "@codemirror/view";
import { type ReactNode, type RefObject, useEffect, useRef } from "react";
import { api, type LinkTarget } from "../lib/api";
import { settings } from "../lib/settings";
import { useAction, useApp } from "../lib/state";
import type { BlockHosts } from "./sections";
import { code, prefix, wrap } from "./commands";
import { completeLinks } from "./complete";
import { livePreview } from "./preview";
import { tr } from "../lib/i18n";

const TOOLS: [string, string, (view: EditorView) => boolean][] = [
  ["H2", tr("Заголовок"), (v) => prefix(v, "## ")],
  ["H3", tr("Підзаголовок"), (v) => prefix(v, "### ")],
  ["B", tr("Жирний, Ctrl+B"), (v) => wrap(v, "**")],
  ["I", tr("Курсив, Ctrl+I"), (v) => wrap(v, "*")],
  [tr("• Список"), tr("Список"), (v) => prefix(v, "- ")],
  [tr("☐ Чекліст"), tr("Список із позначками"), (v) => prefix(v, "- [ ] ")],
  [tr("</> Код"), tr("Код"), code],
  [tr("∑ Формула"), tr("Формула LaTeX"), (v) => wrap(v, "$")],
];

/** Текст читається лише під час створення: для нового тексту зміни `key`. */
export function Editor(props: {
  text: string;
  /** Блоки застосунку під заголовками; є лише на сторінці теми. */
  hosts?: BlockHosts;
  label: string;
  placeholder?: string;
  links: { targets: LinkTarget[]; open: (name: string) => void };
  onChange: (text: string) => void;
  /** Щоб сторінка могла сама вставляти текст. */
  handle?: RefObject<EditorView | null>;
  title: ReactNode;
  tools: ReactNode;
}) {
  const parent = useRef<HTMLDivElement>(null);
  const view = useRef<EditorView>(null);
  const latest = useRef(props);
  latest.current = props;
  const { info, openFile } = useApp();
  const act = useAction();
  const run = useRef(act);
  run.current = act;

  useEffect(() => {
    const { text, hosts, label, handle } = latest.current;
    const editor = new EditorView({
      parent: parent.current!,
      state: EditorState.create({
        doc: text,
        // Вставлене кнопкою до першого кліку в текст має йти в кінець.
        selection: { anchor: text.length },
        extensions: [
          history(),
          keymap.of([
            { key: "Mod-b", run: (v) => wrap(v, "**") },
            { key: "Mod-i", run: (v) => wrap(v, "*") },
            indentWithTab,
            ...defaultKeymap,
            ...historyKeymap,
          ]),
          markdown({ base: markdownLanguage }),
          EditorView.lineWrapping,
          EditorView.theme({}, { dark: settings.theme !== "light" }),
          EditorView.contentAttributes.of({ "aria-label": label, spellcheck: "false" }),
          completeLinks(() => latest.current.links.targets),
          placeholder(latest.current.placeholder ?? ""),
          livePreview({
            hosts,
            attachments: `${info.data_dir}/Вкладення`,
            openUrl: (url) => run.current(() => api.openUrl(url)),
            openPage: (name) => latest.current.links.open(name),
            openAttachment: (name) => openFile({ kind: "note", name }, { name }, tr("Вкладення")),
          }),
          EditorView.updateListener.of((u) => {
            if (u.docChanged) latest.current.onChange(u.state.doc.toString());
          }),
        ],
      }),
    });
    view.current = editor;
    if (handle) handle.current = editor;
    // Блоки застосунку змінюють висоту самі, без участі редактора.
    const resized = new ResizeObserver(() => editor.requestMeasure());
    for (const host of Object.values(hosts ?? {})) resized.observe(host);
    return () => {
      resized.disconnect();
      if (handle) handle.current = null;
      editor.destroy();
    };
  }, []);

  return (
    <div className="editor">
      <div className="editor-tools">
        {TOOLS.map(([label, title, run]) => (
          <button
            key={label}
            title={title}
            // Щоб виділення в тексті не зникло.
            onMouseDown={(e) => e.preventDefault()}
            onClick={() => view.current && run(view.current)}
          >
            {label}
          </button>
        ))}
        <span className="grow" />
        {props.tools}
      </div>
      {props.title}
      <div ref={parent} />
    </div>
  );
}
