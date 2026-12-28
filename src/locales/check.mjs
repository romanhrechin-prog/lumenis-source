// Перевіряє переклади: чи кожен український текст із коду є в en.json і pl.json, чи збігаються
// номери значень `{0}` і чи не лишилося в словниках зайвого. Запуск: npm run check:text
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { parseSync } from "vite";

const root = join(import.meta.dirname, "../..");
const CYRILLIC = /[А-Яа-яіїєґІЇЄҐ]/;
const problems = [];

const files = (folder, extension) =>
  readdirSync(join(root, folder), { recursive: true })
    .filter((name) => extension.test(name))
    .map((name) => join(folder, name));

// ---- Інтерфейс: tr("…") і plural(n, "…", "…", "…") ----

const used = { interface: new Set(), plurals: new Set(), messages: new Set() };

function visit(node, file) {
  if (!node || typeof node !== "object") return;
  if (Array.isArray(node)) return node.forEach((n) => visit(n, file));
  const place = `${file}: `;
  const { type } = node;
  if (type === "ImportDeclaration" || type === "TSLiteralType") return;
  if (type === "CallExpression" && node.callee.name === "tr") {
    const [text, ...values] = node.arguments;
    if (typeof text.value !== "string") problems.push(`${place}tr() приймає лише готовий рядок`);
    else used.interface.add(text.value);
    return visit(values, file);
  }
  if (type === "CallExpression" && node.callee.name === "plural") {
    const [count, ...forms] = node.arguments;
    used.plurals.add(forms.map((f) => f.value).join("|"));
    return visit(count, file);
  }
  // Назви мов однакові в кожній мові.
  if (type === "Literal" && CYRILLIC.test(node.value) && node.value !== "Українська") {
    problems.push(`${place}не перекладається «${node.value}»`);
  }
  if (type === "JSXText" && CYRILLIC.test(node.value)) problems.push(`${place}не перекладається «${node.value.trim()}»`);
  if (type === "TemplateElement" && CYRILLIC.test(node.value.cooked) && node.value.cooked !== "/Вкладення") {
    problems.push(`${place}не перекладається «${node.value.cooked}»`);
  }
  Object.values(node).forEach((child) => visit(child, file));
}
for (const file of files("src", /\.tsx?$/)) {
  const code = readFileSync(join(root, file), "utf8");
  // Помилка для розробника, а не для користувача.
  visit(parseSync(file, code.replace('"useApp поза AppContext"', '""')).program, file);
}

// ---- Rust: усе, що може потрапити у вікно ----

/** Назви папок на диску, слова для пошуку й повідомлення для термінала. */
const NOT_SHOWN = [
  /^(Матеріали|Виконане завдання|Нотатки|Вкладення|Видалене|Завдання\/\{0\}|\{0\}\/Завдання|Шаблони\/Тема\.md|Без назви)$/,
  /^(лекція|лабораторна|вправи|воркшоп|лекторат|інше|лаборатор|розклад|завдання|матеріали|розв язки|файли)$/,
  /^(правильний |не вдалося запустити Lumenis|Нагадування: \{0\}$|Таймер: \{0\}$|Не вдалося запустити Lumenis: )/,
  /^(\{0\} до відновлення \{1\}|\{0\} інша версія \{1\}|\.\{0\}-відновлення)$/,
  /\\[bdw]|CREATE TABLE|ALTER TABLE/,
];

for (const file of [...files("crates/core/src", /\.rs$/), ...files("src-tauri/src", /\.rs$/)]) {
  let code = readFileSync(join(root, file), "utf8").split("#[cfg(test)]")[0];
  code = code.replace(/^\s*\/\/.*$/gm, "").replace(/r#"[\s\S]*?"#/g, "' '").replace(/'\\?"'/g, "' '");
  for (let at; (at = code.indexOf(".pick(")) >= 0; ) {
    // Там уже всі три мови.
    let depth = 0;
    let end = at + 5;
    let quoted = false;
    do {
      const c = code[end];
      if (c === '"' && code[end - 1] !== "\\") quoted = !quoted;
      if (!quoted) depth += c === "(" ? 1 : c === ")" ? -1 : 0;
      end++;
    } while (depth > 0);
    code = code.slice(0, at) + code.slice(end);
  }
  for (const [, literal] of code.matchAll(/"((?:[^"\\]|\\[\s\S])*)"/g)) {
    if (!CYRILLIC.test(literal)) continue;
    let n = 0;
    const text = literal
      .replace(/\\\n\s*/g, "")
      .replace(/\\n/g, "\n")
      .replace(/\{[^{}]*\}/g, () => `{${n++}}`);
    if (!NOT_SHOWN.some((pattern) => pattern.test(text))) used.messages.add(text);
  }
}

// ---- Словники ----

const values = (text) => [...new Set(text.match(/\{\d\}/g))].sort().join();
for (const language of ["en", "pl"]) {
  const dictionary = JSON.parse(readFileSync(join(import.meta.dirname, `${language}.json`), "utf8"));
  for (const [section, texts] of Object.entries(used)) {
    const known = dictionary[section];
    for (const text of texts) {
      if (!known[text]) problems.push(`${language}.json, ${section}: немає «${text}»`);
      else if (values(text) !== values(known[text])) problems.push(`${language}.json: інші значення в «${text}»`);
      else if (section === "plurals" && known[text].split("|").length !== { en: 2, pl: 3 }[language]) {
        problems.push(`${language}.json: не та кількість форм у «${text}»`);
      }
    }
    for (const text of Object.keys(known)) if (!texts.has(text)) problems.push(`${language}.json, ${section}: зайве «${text}»`);
  }
}

if (process.argv.includes("--list")) {
  console.log(JSON.stringify(Object.fromEntries(Object.entries(used).map(([k, v]) => [k, [...v]])), null, 1));
} else if (problems.length) {
  console.error(problems.join("\n"));
  process.exitCode = 1;
} else {
  console.log(`Переклади повні: ${used.interface.size + used.plurals.size + used.messages.size} текстів, 2 мови.`);
}
