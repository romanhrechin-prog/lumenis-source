import { open, save } from "@tauri-apps/plugin-dialog";
import type { FileRef } from "./api";
import { tr } from "./i18n";

/** Системне вікно вибору файлів. Порожній список — користувач передумав. */
export async function pickFiles(title: string): Promise<string[]> {
  return (await open({ multiple: true, title })) ?? [];
}

/** Папка на комп'ютері; `null` — користувач передумав. */
export const pickFolder = (title: string): Promise<string | null> => open({ directory: true, title });

/** Куди зберегти копію файлу; `null` — користувач передумав. */
export const saveFileAs = (name: string): Promise<string | null> => save({ title: tr("Зберегти як"), defaultPath: name });

/** Файл, відкритий для перегляду в Lumenis. */
export interface Preview {
  file: FileRef;
  name: string;
  /** Звідки файл: тема, завдання чи нотатка. */
  place: string;
}

const IMAGES: Record<string, string> = {
  png: "image/png",
  jpg: "image/jpeg",
  jpeg: "image/jpeg",
  jfif: "image/jpeg",
  gif: "image/gif",
  webp: "image/webp",
  avif: "image/avif",
  bmp: "image/bmp",
  svg: "image/svg+xml",
};

/** Їх Lumenis показує як PDF. Той самий список є в `src-tauri/src/office.rs`. */
const DOCUMENTS = ["docx", "doc", "odt", "pptx", "ppt", "odp", "xlsx", "xls", "ods"];

const TEXTS = (
  "txt md csv tsv log json xml yaml yml toml ini html css scss js jsx ts tsx py java kt cs c h cpp hpp rs go rb php " +
  "swift sql sh bat ps1 r m tex lua dart gd ipynb"
).split(" ");

const extensionOf = (name: string) => /\.([^.]+)$/.exec(name)?.[1].toLowerCase() ?? "";

export const isDocument = (name: string) => DOCUMENTS.includes(extensionOf(name));

/** Тип зображення; `null` — файл не є зображенням. */
export const imageType = (name: string): string | null => IMAGES[extensionOf(name)] ?? null;

/** `application/pdf`, `text/plain` або тип зображення; `null` — такий файл Lumenis показати не може. */
export function previewType(name: string): string | null {
  const extension = extensionOf(name);
  if (extension === "pdf" || isDocument(name)) return "application/pdf";
  return TEXTS.includes(extension) ? "text/plain" : imageType(name);
}
