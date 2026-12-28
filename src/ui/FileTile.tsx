import { Download, X } from "lucide-react";
import { type ReactNode, useEffect, useState } from "react";
import { api, type Attachment, type FileRef } from "../lib/api";
import { imageType, saveFileAs } from "../lib/files";
import { tr } from "../lib/i18n";
import { fileNote, fileType } from "../lib/labels";
import { useApp } from "../lib/state";

type TileFile = Pick<Attachment, "name" | "url" | "size" | "missing">;

/** Більші зображення на плитці не показуються, щоб список відкривався одразу. */
const PICTURE_LIMIT = 15 * 1024 ** 2;

/** Адреса зображення для плитки; `null` — це не зображення або воно ще читається. */
function usePicture(file: TileFile, from: FileRef | null): string | null {
  const [url, setUrl] = useState<string | null>(null);
  const type = !file.url && !file.missing && file.size <= PICTURE_LIMIT ? imageType(file.name) : null;
  const key = JSON.stringify(from);
  useEffect(() => {
    if (!type || !from) return;
    let made = "";
    let current = true;
    api.readFile(from).then(
      (bytes) => {
        if (current) setUrl((made = URL.createObjectURL(new Blob([bytes], { type }))));
      },
      () => {},
    );
    return () => {
      current = false;
      setUrl(null);
      URL.revokeObjectURL(made);
    };
    // from описаний у key
  }, [key, type]);
  return url;
}

/**
 * Файл прямокутною плиткою: клік відкриває його, кнопки в кутку з'являються під курсором.
 * `small` — низька плитка для файлів усередині завдання.
 */
export function FileTile(props: {
  file: TileFile;
  /** `null` — файл ще не збережено, тож відкрити його не можна. */
  from: FileRef | null;
  /** Звідки файл: видно у вікні перегляду. */
  place: string;
  small?: boolean;
  /** Зображення видно просто на плитці. */
  picture?: boolean;
  /** Рядок під назвою; без нього — розмір. */
  about?: ReactNode;
  actions?: ReactNode;
}) {
  const { file, from, place, small } = props;
  const { openFile } = useApp();
  const picture = usePicture(file, props.picture ? from : null);
  const classes = ["file-tile", small && "small", file.missing && "missing", picture && "pictured"];
  const name = file.name || file.url!;
  const content = (
    <>
      <span className="badge">{fileType(file)}</span>
      <strong>{name}</strong>
      {!small && !props.about && (
        <span className="file-about small">
          <span className="ellipsis">{place}</span>
          <span>{fileNote(file)}</span>
        </span>
      )}
    </>
  );
  return (
    <li className={classes.filter(Boolean).join(" ")}>
      {picture && <img src={picture} alt="" />}
      {from ? (
        <button
          type="button"
          className="file-open"
          title={[name, place, fileNote(file)].join("\n")}
          onClick={() => openFile(from, file, place)}
        >
          {content}
        </button>
      ) : (
        <div className="file-open" title={name}>
          {content}
        </div>
      )}
      {props.about && <div className="file-about small">{props.about}</div>}
      {props.actions && <div className="file-actions">{props.actions}</div>}
    </li>
  );
}

export function RemoveFile(props: { name: string; onClick: () => void }) {
  const label = tr("Видалити {0}", props.name);
  return (
    <button type="button" aria-label={label} title={label} onClick={props.onClick}>
      <X size={14} />
    </button>
  );
}

/** Зберігає копію файлу там, де скажуть. */
export function SaveFile({ name, from }: { name: string; from: FileRef }) {
  const { notify } = useApp();
  const save = async () => {
    try {
      const target = await saveFileAs(name);
      if (!target) return;
      await api.saveFile(from, target);
      notify(tr("Збережено: {0}", target));
    } catch (e) {
      notify(String(e));
    }
  };
  return (
    <button type="button" aria-label={tr("Зберегти «{0}» як…", name)} title={tr("Зберегти як…")} onClick={save}>
      <Download size={15} />
    </button>
  );
}
