// Готує update.json: за ним Lumenis дізнається про нову версію.
//   node release/manifest.mjs check                     номер версії однаковий усюди, зміни описано
//   node release/manifest.mjs write пакет.rpm куди.json   поруч із пакетом має лежати пакет.rpm.sig
import { readFileSync, writeFileSync } from "node:fs";
import { basename } from "node:path";

const RELEASES = "https://github.com/romanhrechin-prog/lumenis-releases/releases/download";

function fail(message) {
  console.error(message);
  process.exit(1);
}

function read() {
  const version = /^version = "(.+)"$/m.exec(readFileSync("Cargo.toml", "utf8"))?.[1];
  if (!/^\d+\.\d+\.\d+$/.test(version ?? "")) fail(`Номер версії в Cargo.toml має бути вигляду 0.2.0, а там ${version}`);
  const other = JSON.parse(readFileSync("package.json", "utf8")).version;
  if (other !== version) fail(`У package.json версія ${other}, а в Cargo.toml ${version}`);
  const section = readFileSync("CHANGELOG.md", "utf8").split(/^## /m).find((s) => s.split("\n")[0].trim() === version);
  const notes = section?.split("\n").slice(1).join("\n").trim();
  if (!notes) fail(`У CHANGELOG.md немає розділу «## ${version}»`);
  return { version, notes };
}

const [mode, file, target] = process.argv.slice(2);
const { version, notes } = read();
if (mode === "write") {
  const name = basename(file);
  if (!name.includes(`-${version}-`)) fail(`Пакет ${name} не версії ${version}`);
  const manifest = {
    version,
    notes,
    pub_date: new Date().toISOString(),
    platforms: {
      "linux-x86_64-rpm": {
        url: `${RELEASES}/v${version}/${name}`,
        signature: readFileSync(`${file}.sig`, "utf8").trim(),
      },
    },
  };
  writeFileSync(target, JSON.stringify(manifest, null, 2) + "\n");
}
console.log(version);
