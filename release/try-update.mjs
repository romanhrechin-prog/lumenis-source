// Проба оновлення: справжня встановлена стара версія оновлюється до нової через своє вікно.
// Запускається в одноразовій Fedora (release/fedora.sh), де github.com веде на сервер звідси.
//   node try-update.mjs новий.rpm update.json
import { execFileSync, spawn } from "node:child_process";
import { existsSync, readdirSync, readFileSync, readlinkSync, writeFileSync } from "node:fs";
import { createServer } from "node:https";
import { setTimeout as sleep } from "node:timers/promises";

const [file, manifestFile] = process.argv.slice(2);
const { CERT, KEY, DATA, SCREENSHOTS } = process.env;
const manifest = JSON.parse(readFileSync(manifestFile, "utf8"));
const address = new URL(manifest.platforms["linux-x86_64-rpm"].url).pathname;
const channel = "/romanhrechin-prog/lumenis-releases/releases/download/channels/stable.json";
const good = readFileSync(file);
const forged = Buffer.from(good);
forged[forged.length - 1000] ^= 1;

function step(text) {
  console.log(`✓ ${text}`);
}
function check(ok, text) {
  if (!ok) throw new Error(text);
}

// ---- Сервер замість github.com ----
let serving = "cut";
let downloads = 0;
createServer({ cert: readFileSync(CERT), key: readFileSync(KEY) }, (request, response) => {
  if (request.url === channel) return response.end(JSON.stringify(manifest));
  if (request.url !== address) return response.writeHead(404).end();
  downloads++;
  response.setHeader("Content-Length", good.length);
  if (serving === "cut") return response.write(good.subarray(0, good.length / 2), () => response.destroy());
  response.end(serving === "forged" ? forged : good);
}).listen(443);

// ---- Керування вікном ----
const driver = spawn("WebKitWebDriver", ["--port=4444"], {
  stdio: "inherit",
  env: { ...process.env, TAURI_WEBVIEW_AUTOMATION: "true" },
});
async function call(method, path, body) {
  const response = await fetch(`http://127.0.0.1:4444${path}`, {
    method,
    headers: body && { "Content-Type": "application/json" },
    body: body && JSON.stringify(body),
  });
  const { value } = await response.json();
  if (!response.ok) throw new Error(`${path}: ${value.message}`);
  return value;
}
async function open() {
  for (let i = 0; ; i++) {
    try {
      const { sessionId } = await call("POST", "/session", {
        capabilities: { alwaysMatch: { "webkitgtk:browserOptions": { binary: "/usr/bin/lumenis", args: [] } } },
      });
      return `/session/${sessionId}`;
    } catch (e) {
      if (i === 20) throw e;
      await sleep(500);
    }
  }
}
const run = (window, script, ...args) => call("POST", `${window}/execute/sync`, { script, args });
const invoke = (window, command, args = {}) =>
  call("POST", `${window}/execute/async`, {
    script: "const [c, a, done] = arguments; window.__TAURI_INTERNALS__.invoke(c, a).then(done, (e) => done({ error: String(e) }))",
    args: [command, args],
  });
async function wait(what, attempt, seconds = 60) {
  for (const end = Date.now() + seconds * 1000; Date.now() < end; await sleep(300)) {
    const found = await attempt();
    if (found) return found;
  }
  throw new Error(`Не дочекалися: ${what}`);
}
async function picture(window, name) {
  if (SCREENSHOTS) writeFileSync(`${SCREENSHOTS}/${name}.png`, Buffer.from(await call("GET", `${window}/screenshot`), "base64"));
}
const press = (window, selector) => run(window, "document.querySelector(arguments[0]).click()", selector);

const installed = () => execFileSync("rpm", ["-q", "--qf", "%{VERSION}", "lumenis"], { encoding: "utf8" });
/** Запущені процеси Lumenis, програма яких не замінена новою. */
const running = () =>
  readdirSync("/proc").filter((pid) => {
    try {
      return /^\d+$/.test(pid) && readlinkSync(`/proc/${pid}/exe`) === "/usr/bin/lumenis";
    } catch {
      return false;
    }
  });

async function main() {
  const old = installed();
  check(old !== manifest.version, `Уже встановлено ${old}`);
  let window = await open();
  const semester = { name: "Проба оновлення", program: "", start_date: "2026-10-01", end_date: "2027-02-15" };
  await wait("старт Lumenis", async () => typeof (await invoke(window, "semesters")).length === "number");
  await invoke(window, "create_semester", { input: semester });
  await run(window, "location.reload()");
  step(`Встановлена версія ${old} працює`);

  await wait("кнопку «Оновити»", () => run(window, "return !!document.querySelector('.sidebar .update-button')"), 30).catch(async (e) => {
    // Сам Lumenis про невдалу фонову перевірку мовчить.
    throw new Error(`${e.message}. Перевірка каже: ${JSON.stringify(await invoke(window, "check_update", { beta: false }))}`);
  });
  await picture(window, "1-кнопка");
  await press(window, ".update-button");
  await sleep(500);
  const notes = await run(window, "return document.querySelector('dialog .changes').innerText");
  check(manifest.notes.includes(notes.split("\n")[0]), `Не той опис змін: ${notes}`);
  await picture(window, "2-вікно");
  step(`Lumenis знайшов ${manifest.version} і показав зміни`);

  for (const [mode, name] of [["cut", "Обірване завантаження"], ["forged", "Підмінений пакет"]]) {
    serving = mode;
    await press(window, "dialog .button.primary");
    const error = await wait("помилку", () => run(window, "return document.querySelector('dialog .error')?.innerText"));
    await picture(window, `3-${mode}`);
    check(installed() === old, `${name}: версія змінилася`);
    check(running().length > 0, `${name}: Lumenis закрився`);
    step(`${name}: лишилася ${old}. «${error}»`);
  }
  check(downloads === 4, `Завантажень ${downloads}, а мало бути 3 спроби після обриву й одна з підміною`);

  serving = "good";
  const before = running();
  await press(window, "dialog .button.primary");
  await wait(`встановлення ${manifest.version}`, async () => {
    if (installed() === manifest.version) return true;
    // Після перезапуску вікна вже немає, і це теж успіх.
    const error = await run(window, "return document.querySelector('dialog .error')?.innerText").catch(() => null);
    check(!error, `Lumenis не встановив оновлення: ${error}`);
  });
  await wait("перезапуск", () => running().some((pid) => !before.includes(pid)));
  step(`Оновлено до ${manifest.version}, Lumenis перезапустився сам`);

  await call("DELETE", window).catch(() => {});
  running().forEach((pid) => process.kill(Number(pid)));
  await wait("закриття", () => running().length === 0);
  window = await open();
  await wait("старт нової версії", async () => (await invoke(window, "app_info")).version === manifest.version);
  const semesters = await invoke(window, "semesters");
  check(semesters.length === 1 && semesters[0].name === semester.name, `Дані зникли: ${JSON.stringify(semesters)}`);
  check(existsSync(`${DATA}/lumenis.v${old}.db`), "Немає копії бази");
  await sleep(6000);
  check(!(await run(window, "return !!document.querySelector('.update-button')")), "Нова версія знову пропонує оновитися");
  await picture(window, "4-після");
  step("Дані на місці, копія бази є, повторно оновитися не пропонує");
  await call("DELETE", window);
}

let failed = false;
await main().catch((e) => {
  failed = true;
  console.error(`✗ ${e.stack}`);
});
driver.kill();
process.exit(failed ? 1 : 0);
