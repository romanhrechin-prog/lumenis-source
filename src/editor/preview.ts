/**
 * Редагування «як в Obsidian»: розмітка Markdown видно лише там, де стоїть курсор,
 * а під заголовками «Матеріали», «Завдання» й «Виконане завдання» живуть блоки застосунку.
 */
import { ensureSyntaxTree, syntaxTree } from "@codemirror/language";
import { EditorState, type Extension, type Range, StateEffect, StateField } from "@codemirror/state";
import { Decoration, type DecorationSet, EditorView, WidgetType } from "@codemirror/view";
import type { SyntaxNode } from "@lezer/common";
import katex from "katex";
import { type Block, type BlockHosts, findSection, sectionTitle } from "./sections";
import { convertFileSrc } from "@tauri-apps/api/core";
import { fileType } from "../lib/labels";
import { tr } from "../lib/i18n";

/** Що редактор знає про решту застосунку. */
export interface PreviewContext {
  /** Лише на сторінці теми. */
  hosts?: BlockHosts;
  /** Повна адреса папки «Вкладення». */
  attachments: string;
  openUrl: (url: string) => void;
  /** Нотатка або тема з посилання `[[…]]`. */
  openPage: (name: string) => void;
  openAttachment: (name: string) => void;
}

interface Preview {
  focused: boolean;
  decorations: DecorationSet;
  /** Обов'язкові заголовки разом із переносами рядків довкола: їх не можна змінити. */
  locked: number[];
}

class Bullet extends WidgetType {
  eq() {
    return true;
  }
  toDOM() {
    const dot = document.createElement("span");
    dot.className = "md-bullet";
    dot.textContent = "•";
    return dot;
  }
}

class Checkbox extends WidgetType {
  constructor(readonly checked: boolean) {
    super();
  }
  eq(other: Checkbox) {
    return other.checked === this.checked;
  }
  toDOM(view: EditorView) {
    const box = document.createElement("input");
    box.type = "checkbox";
    box.checked = this.checked;
    box.onmousedown = (e) => e.preventDefault();
    box.onclick = (e) => {
      e.preventDefault();
      const from = view.posAtDOM(box);
      view.dispatch({ changes: { from: from + 1, to: from + 2, insert: this.checked ? " " : "x" } });
    };
    return box;
  }
  ignoreEvent() {
    return true;
  }
}

class Formula extends WidgetType {
  constructor(
    readonly source: string,
    readonly display: boolean,
  ) {
    super();
  }
  eq(other: Formula) {
    return other.source === this.source && other.display === this.display;
  }
  toDOM() {
    const box = document.createElement("span");
    box.className = this.display ? "md-formula display" : "md-formula";
    katex.render(this.source, box, { displayMode: this.display, throwOnError: false });
    return box;
  }
  ignoreEvent() {
    return false;
  }
}

class Hint extends WidgetType {
  eq() {
    return true;
  }
  toDOM() {
    const hint = document.createElement("span");
    hint.className = "md-hint";
    hint.textContent = tr("Напиши тут…");
    return hint;
  }
  ignoreEvent() {
    return false;
  }
}

/** Назва відомого розділу мовою інтерфейсу. */
class Heading extends WidgetType {
  constructor(readonly title: string) {
    super();
  }
  eq(other: Heading) {
    return other.title === this.title;
  }
  toDOM() {
    const title = document.createElement("span");
    title.textContent = this.title;
    return title;
  }
  ignoreEvent() {
    return false;
  }
}

/** Місце для React: вміст малює TopicPage через portal у той самий елемент. */
class BlockWidget extends WidgetType {
  constructor(
    readonly block: Block,
    readonly host: HTMLElement,
  ) {
    super();
  }
  eq(other: BlockWidget) {
    return other.host === this.host;
  }
  toDOM() {
    return this.host;
  }
  ignoreEvent() {
    return true;
  }
}

const IMAGE = /\.(png|jpe?g|gif|webp|avif|svg|bmp)$/i;

/** Вставлене `![[файл]]` і його місце відносно початку групи. */
interface Embedded {
  name: string;
  from: number;
  to: number;
}

/** Файл прямокутною плиткою; зображення видно просто на ній. Клік відкриває перегляд. */
function tile({ name, from, to }: Embedded, folder: string): HTMLElement {
  const box = document.createElement("span");
  box.className = "file-tile";
  box.dataset.file = name;
  box.title = name;
  if (IMAGE.test(name)) {
    const image = document.createElement("img");
    image.alt = "";
    image.src = convertFileSrc(`${folder}/${name}`);
    image.onload = () => box.classList.add("pictured");
    image.onerror = () => {
      image.remove();
      box.classList.add("missing");
      box.title = tr("{0} — немає у «Вкладення»", name);
    };
    box.append(image);
  }
  const badge = document.createElement("span");
  badge.className = "badge";
  badge.textContent = fileType({ name, url: null });
  const title = document.createElement("strong");
  title.textContent = name;
  const remove = document.createElement("span");
  remove.className = "file-remove";
  remove.dataset.remove = `${from}-${to}`;
  remove.title = tr("Прибрати з нотатки");
  remove.textContent = "✕";
  box.append(badge, title, remove);
  return box;
}

/** Файли, вставлені підряд, стоять плитками в ряд. */
class Tiles extends WidgetType {
  constructor(
    readonly files: Embedded[],
    readonly folder: string,
    /** Файли займають власні рядки, а не стоять посеред тексту. */
    readonly block: boolean,
  ) {
    super();
  }
  eq(other: Tiles) {
    return JSON.stringify(this) === JSON.stringify(other);
  }
  toDOM() {
    const row = document.createElement(this.block ? "div" : "span");
    row.className = this.block ? "file-tiles in-text" : "file-tiles inline";
    row.append(...this.files.map((file) => tile(file, this.folder)));
    return row;
  }
  ignoreEvent() {
    return false;
  }
}

const hide = Decoration.replace({});
const STYLES: Record<string, string> = {
  StrongEmphasis: "md-bold",
  Emphasis: "md-italic",
  Strikethrough: "md-strike",
  InlineCode: "md-code",
};
const MATH = /\$\$([\s\S]+?)\$\$|\$(?!\s)([^$\n]+?)(?<!\s)\$(?!\d)/g;
/** Рядок, у якому немає нічого, крім вставлених файлів. */
const ONLY_FILES = /^\s*(?:!\[\[[^[\]\n|]+(?:\|[^[\]\n]+)?\]\]\s*)+$/;
const WIKI = /(!?)\[\[([^[\]\n|]+)(?:\|([^[\]\n]+))?\]\]/g;

function build(state: EditorState, focused: boolean, { hosts, attachments }: PreviewContext): Preview {
  const { doc } = state;
  const text = doc.toString();
  const ranges: Range<Decoration>[] = [];
  const locked: number[] = [];
  const seen = new Set<Block>();
  const touched = (from: number, to: number) =>
    focused && state.selection.ranges.some((r) => r.from <= to && r.to >= from);
  const tree = ensureSyntaxTree(state, doc.length, 200) ?? syntaxTree(state);

  const code: [number, number][] = [];
  tree.iterate({
    enter: (n) => {
      if (n.name === "FencedCode" || n.name === "InlineCode") code.push([n.from, n.to]);
    },
  });
  const inside = (list: [number, number][], from: number, to: number) =>
    list.some(([a, b]) => a <= from && b >= to);

  /** Формули й посилання [[…]]: розмітка всередині них нічого не означає. */
  const opaque: [number, number][] = [];
  for (const match of text.matchAll(MATH)) {
    const from = match.index;
    const to = from + match[0].length;
    if (code.some(([a, b]) => a < to && b > from)) continue;
    // Формула не може поглинути заголовок розділу.
    if (/^#{1,6} /m.test(match[0])) continue;
    opaque.push([from, to]);
    if (!touched(from, to)) {
      const widget = new Formula((match[1] ?? match[2]).trim(), match[1] !== undefined);
      ranges.push(Decoration.replace({ widget }).range(from, to));
    }
  }

  /** Сусідні рядки з файлами, у яких немає курсора, стають однією групою плиток. */
  const groups: { from: number; to: number; files: Embedded[] }[] = [];
  const addFile = (name: string, from: number, to: number) => {
    const line = doc.lineAt(from);
    if (!ONLY_FILES.test(line.text) || touched(line.from, line.to)) {
      const widget = new Tiles([{ name, from: 0, to: to - from }], attachments, false);
      ranges.push(Decoration.replace({ widget }).range(from, to));
      return;
    }
    let group = groups[groups.length - 1];
    if (!group || line.from > group.to + 1) groups.push((group = { from: line.from, to: line.to, files: [] }));
    group.to = line.to;
    group.files.push({ name, from: from - group.from, to: to - group.from });
  };

  // Посилання й вкладення Obsidian, яких звичайний Markdown не знає.
  for (const match of text.matchAll(WIKI)) {
    const from = match.index;
    const to = from + match[0].length;
    if ([...code, ...opaque].some(([a, b]) => a < to && b > from)) continue;
    opaque.push([from, to]);
    const name = match[2].trim();
    if (touched(from, to)) {
      ranges.push(Decoration.mark({ class: "md-link" }).range(from, to));
    } else if (match[1]) {
      addFile(name, from, to);
    } else {
      const start = match[3] ? from + match[0].indexOf("|") + 1 : from + 2;
      ranges.push(hide.range(from, start), hide.range(to - 2, to));
      ranges.push(Decoration.mark({ class: "md-link", attributes: { "data-page": name } }).range(start, to - 2));
    }
  }

  for (const { from, to, files } of groups) {
    ranges.push(Decoration.replace({ widget: new Tiles(files, attachments, true), block: true }).range(from, to));
  }

  const lineClass = (from: number, to: number, name: string, attributes?: Record<string, string>) => {
    for (let pos = from; pos <= to; ) {
      const line = doc.lineAt(pos);
      ranges.push(Decoration.line({ class: name, attributes }).range(line.from));
      pos = line.to + 1;
    }
  };
  const marks = (node: SyntaxNode, name: string) => node.getChildren(name);

  tree.iterate({
    enter: ({ name, from, to, node }) => {
      if (inside(opaque, from, to)) return false;

      if (name.startsWith("ATXHeading")) {
        const line = doc.lineAt(from);
        const level = Number(name.slice(-1));
        const title = text.slice(from, to).replace(/^#+\s*/, "").trim();
        const known = hosts && level === 2 && from === line.from ? findSection(title) : undefined;
        const id = known?.block ? (known.id as Block) : undefined;
        const block = id && !seen.has(id) ? id : undefined;
        const required = !!block && !!known!.required;
        lineClass(from, from, `md-h${level}`, required ? { "data-note": tr("обов'язковий блок шаблону") } : undefined);
        if (hosts && block) {
          seen.add(block);
          const widget = new BlockWidget(block, hosts[block]);
          ranges.push(Decoration.widget({ widget, block: true, side: 1 }).range(line.to));
        }
        if (required) {
          const start = Math.max(0, line.from - 1);
          const end = Math.min(doc.length, line.to + 1);
          // Сусідні заголовки зливаються: проміжки не повинні перетинатися.
          if (locked.length && start <= locked[locked.length - 1]) locked[locked.length - 1] = end;
          else locked.push(start, end);
        }
        if (required || !touched(line.from, line.to)) {
          const mark = node.getChild("HeaderMark");
          const end = mark ? Math.min(line.to, mark.to + 1) : from;
          if (end > from) ranges.push(hide.range(from, end));
          // Сторінку могли створити іншою мовою: у файлі назва лишається, а видно перекладену.
          const shown = known ? sectionTitle(title) : title;
          if (shown !== title) ranges.push(Decoration.replace({ widget: new Heading(shown) }).range(end, line.to));
        }
        // Порожній розділ підказує, що тут можна писати.
        if (level === 2 && !block && line.number < doc.lines) {
          const next = doc.line(line.number + 1);
          const empty = /^\s*(#{1,2} |$)/.test(text.slice(line.to));
          if (empty && !next.length && !touched(next.from, next.to)) {
            ranges.push(Decoration.widget({ widget: new Hint(), side: 1 }).range(next.from));
          }
        }
        return;
      }

      if (STYLES[name]) {
        ranges.push(Decoration.mark({ class: STYLES[name] }).range(from, to));
        if (!touched(from, to)) {
          const kind = { InlineCode: "CodeMark", Strikethrough: "StrikethroughMark" }[name] ?? "EmphasisMark";
          for (const mark of marks(node, kind)) ranges.push(hide.range(mark.from, mark.to));
        }
      } else if (name === "FencedCode") {
        lineClass(from, to, "md-fence");
        return false;
      } else if (name === "Blockquote") {
        lineClass(from, to, "md-quote");
      } else if (name === "QuoteMark") {
        const line = doc.lineAt(from);
        if (!touched(line.from, line.to)) ranges.push(hide.range(from, Math.min(line.to, to + 1)));
      } else if (name === "ListItem") {
        const mark = node.getChild("ListMark");
        if (mark && node.parent?.name === "BulletList") {
          const task = node.getChild("Task")?.getChild("TaskMarker");
          if (task && !touched(mark.from, task.to - 1)) {
            const checked = /x/i.test(text.slice(task.from, task.to));
            ranges.push(hide.range(mark.from, task.from));
            ranges.push(Decoration.replace({ widget: new Checkbox(checked) }).range(task.from, task.to));
            if (checked) {
              const end = doc.lineAt(task.to).to;
              if (end > task.to) ranges.push(Decoration.mark({ class: "md-done" }).range(task.to, end));
            }
          } else if (!task && !touched(mark.from, mark.to)) {
            ranges.push(Decoration.replace({ widget: new Bullet() }).range(mark.from, mark.to));
          }
        }
      } else if (name === "Link") {
        const url = node.getChild("URL");
        if (url) {
          const address = text.slice(url.from, url.to);
          const [open, close] = marks(node, "LinkMark");
          const shown = touched(from, to);
          const attributes: Record<string, string> = shown ? {} : { "data-url": address };
          ranges.push(Decoration.mark({ class: "md-link", attributes }).range(from, to));
          if (!shown && open && close && close.from > open.to) {
            ranges.push(hide.range(open.from, open.to), hide.range(close.from, to));
          }
        }
        return false;
      } else if (name === "URL") {
        const attributes: Record<string, string> = touched(from, to) ? {} : { "data-url": text.slice(from, to) };
        ranges.push(Decoration.mark({ class: "md-link", attributes }).range(from, to));
      }
    },
  });

  return { focused, decorations: Decoration.set(ranges, true), locked };
}

/** Прибирає посилання на файл із тексту; якщо рядок спорожнів, то разом із ним. Сам файл лишається у «Вкладення». */
function removeFile(view: EditorView, tiles: HTMLElement, place: string) {
  const start = view.posAtDOM(tiles);
  let [from, to] = place.split("-").map((n) => start + Number(n));
  const { doc } = view.state;
  const line = doc.lineAt(from);
  if (!(line.text.slice(0, from - line.from) + line.text.slice(to - line.from)).trim()) {
    from = line.from;
    to = Math.min(doc.length, line.to + 1);
  }
  view.dispatch({ changes: { from, to }, userEvent: "delete" });
}

const setFocused = StateEffect.define<boolean>();

export function livePreview(context: PreviewContext): Extension {
  const field = StateField.define<Preview>({
    create: (state) => build(state, false, context),
    update(value, tr) {
      let { focused } = value;
      for (const effect of tr.effects) if (effect.is(setFocused)) focused = effect.value;
      const same = !tr.docChanged && !tr.selection && focused === value.focused;
      return same ? value : build(tr.state, focused, context);
    },
    provide: (f) => EditorView.decorations.from(f, (value) => value.decorations),
  });
  return [
    field,
    EditorState.changeFilter.of((change) => {
      const { locked } = change.startState.field(field);
      return locked.length ? locked : true;
    }),
    EditorView.focusChangeEffect.of((_, focusing) => setFocused.of(focusing)),
    EditorView.domEventHandlers({
      mousedown(event, view) {
        const selector = "[data-remove], [data-url], [data-page], [data-file]";
        const target = (event.target as HTMLElement).closest<HTMLElement>(selector);
        if (!target || event.button !== 0) return false;
        const { url, page, file, remove } = target.dataset;
        event.preventDefault();
        if (remove) removeFile(view, target.closest<HTMLElement>(".file-tiles")!, remove);
        else if (url) context.openUrl(url);
        else if (page) context.openPage(page);
        else if (file) context.openAttachment(file);
        return true;
      },
    }),
  ];
}
