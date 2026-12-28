import { ArrowUpRight, ChevronLeft, ChevronRight, Minus, Plus, X } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { api } from "../lib/api";
import { isDocument, type Preview, previewType } from "../lib/files";
import { fileSize, fileType } from "../lib/labels";
import type { PdfDocument } from "../lib/pdf";
import { useLeave } from "../lib/motion";
import { useApp } from "../lib/state";
import { plural, tr } from "../lib/i18n";

const ZOOMS = [0.1, 0.25, 0.33, 0.5, 0.67, 0.75, 0.9, 1, 1.1, 1.25, 1.5, 1.75, 2, 2.5, 3, 4, 5];
/** Наступний масштаб у списку; невеликий запас, бо «за шириною» дає дробові числа. */
const nextZoom = (zoom: number, step: 1 | -1) =>
  (step > 0 ? ZOOMS.find((z) => z > zoom * 1.02) : [...ZOOMS].reverse().find((z) => z < zoom * 0.98)) ?? zoom;

/** Те, що вміє відкритий файл. `null` замість масштабу — вписати у вікно. */
interface Shown {
  zoom: number;
  setZoom: (zoom: number | null) => void;
  page?: number;
  pages?: number;
  setPage?: (page: number) => void;
}

/** Панель справа з PDF, документом або зображенням поверх поточного екрана. */
export function Viewer({ preview, onClose }: { preview: Preview; onClose: () => void }) {
  const { file, name, place } = preview;
  const { openFile } = useApp();
  const dialog = useRef<HTMLDialogElement>(null);
  const [data, setData] = useState<ArrayBuffer | null>(null);
  const [size, setSize] = useState(0);
  const [shown, setShown] = useState<Shown | null>(null);
  const [error, setError] = useState("");
  useLeave(dialog, { opacity: 0, translate: "60px 0" });
  const type = previewType(name);
  const converted = isDocument(name);

  useEffect(() => {
    if (!dialog.current!.open) {
      dialog.current!.showModal();
      // Інакше фокус отримує перша кнопка.
      dialog.current!.focus();
    }
    if (!type) return;
    let current = true;
    api.readFile(file).then(
      (bytes) => {
        if (!current) return;
        // Розмір PDF, зробленого з документа, нічого не каже про сам документ.
        if (!converted) setSize(bytes.byteLength);
        setData(bytes);
      },
      (e) => current && setError(String(e)),
    );
    return () => {
      current = false;
    };
  }, [file]);

  // Коліщатко з Ctrl змінює масштаб. React слухає його пасивно, тож додаємо самі.
  const latest = useRef(shown);
  latest.current = shown;
  useEffect(() => {
    let last = 0;
    const wheel = (e: WheelEvent) => {
      if (!e.ctrlKey) return;
      e.preventDefault();
      const view = latest.current;
      if (!view || !e.deltaY || e.timeStamp - last < 80) return;
      last = e.timeStamp;
      view.setZoom(nextZoom(view.zoom, e.deltaY < 0 ? 1 : -1));
    };
    const element = dialog.current!;
    element.addEventListener("wheel", wheel, { passive: false });
    return () => element.removeEventListener("wheel", wheel);
  }, []);

  const press = (e: React.KeyboardEvent) => {
    if (!shown) return;
    const { page, setPage } = shown;
    if (e.ctrlKey && (e.code === "Equal" || e.code === "NumpadAdd")) shown.setZoom(nextZoom(shown.zoom, 1));
    else if (e.ctrlKey && (e.code === "Minus" || e.code === "NumpadSubtract")) shown.setZoom(nextZoom(shown.zoom, -1));
    else if (e.ctrlKey && e.code === "Digit0") shown.setZoom(null);
    else if (page && !e.ctrlKey && e.code === "ArrowRight") setPage!(page + 1);
    else if (page && !e.ctrlKey && e.code === "ArrowLeft") setPage!(page - 1);
    else return;
    e.preventDefault();
  };
  const openOutside = () => api.openFile(file).then(onClose, (e) => setError(String(e)));

  const View = type === "application/pdf" ? PdfView : type === "text/plain" ? TextView : ImageView;
  return (
    <dialog
      ref={dialog}
      tabIndex={-1}
      className="viewer"
      aria-label={name}
      onKeyDown={press}
      onClick={(e) => e.target === dialog.current && onClose()}
      onCancel={(e) => {
        e.preventDefault();
        onClose();
      }}
    >
      <header>
        <span className="badge">{fileType({ name, url: null })}</span>
        <div className="grow">
          <h2 className="ellipsis">{name}</h2>
          <p className="muted small ellipsis">
            {[place, shown?.pages && plural(shown.pages, "сторінка", "сторінки", "сторінок"), size > 0 && fileSize(size)]
              .filter(Boolean)
              .join(" · ")}
          </p>
        </div>
        <button className="button" onClick={openOutside}>
          {tr("Відкрити в системі")} <ArrowUpRight size={15} />
        </button>
        <button className="button icon" aria-label={tr("Закрити")} onClick={onClose}>
          <X size={18} />
        </button>
      </header>
      <div className="viewer-body">
        {error ? (
          <div className="empty">
            <p role="alert" className="selectable">{error}</p>
            <p className="secondary">{tr("Спробуй відкрити файл в іншій програмі: кнопка «Відкрити в системі» вгорі.")}</p>
          </div>
        ) : !type ? (
          <div className="empty">
            <h2>{tr("Такий файл Lumenis показати не може")}</h2>
            <p className="secondary">{tr("Його відкриє програма, призначена для цього типу файлів.")}</p>
            <button className="button primary" onClick={openOutside}>
              {tr("Відкрити в системі")} <ArrowUpRight size={15} />
            </button>
          </div>
        ) : data ? (
          <View
            data={data}
            type={type}
            name={name}
            onShow={setShown}
            onError={setError}
            onLink={(url) => openFile(file, { name: url, url }, place)}
          />
        ) : (
          <p className="muted center" role="status">
            {converted ? tr("Готую документ до перегляду. Уперше це може тривати кілька секунд…") : tr("Відкриваю…")}
          </p>
        )}
      </div>
      {shown && !error && (
        <footer>
          {shown.pages && (
            <>
              <button
                className="button icon"
                aria-label={tr("Попередня сторінка")}
                disabled={shown.page === 1}
                onClick={() => shown.setPage!(shown.page! - 1)}
              >
                <ChevronLeft size={16} />
              </button>
              <span>
                {tr("Стор. {0} з {1}", shown.page, shown.pages)}
              </span>
              <button
                className="button icon"
                aria-label={tr("Наступна сторінка")}
                disabled={shown.page === shown.pages}
                onClick={() => shown.setPage!(shown.page! + 1)}
              >
                <ChevronRight size={16} />
              </button>
            </>
          )}
          <span className="grow" />
          <div className="zoom">
            <button aria-label={tr("Зменшити")} onClick={() => shown.setZoom(nextZoom(shown.zoom, -1))}>
              <Minus size={15} />
            </button>
            <button title={tr("Вписати у вікно")} onClick={() => shown.setZoom(null)}>
              {Math.round(shown.zoom * 100)} %
            </button>
            <button aria-label={tr("Збільшити")} onClick={() => shown.setZoom(nextZoom(shown.zoom, 1))}>
              <Plus size={15} />
            </button>
          </div>
        </footer>
      )}
    </dialog>
  );
}

interface ViewProps {
  data: ArrayBuffer;
  type: string;
  name: string;
  onShow: (shown: Shown) => void;
  onError: (message: string) => void;
  onLink: (url: string) => void;
}

/** Довший файл показується не весь, щоб вікно не завмерло. */
const TEXT_LIMIT = 500_000;

function TextView({ data }: ViewProps) {
  const text = useMemo(() => new TextDecoder().decode(data.slice(0, TEXT_LIMIT)), [data]);
  return (
    <div className="text-view" tabIndex={-1}>
      <pre className="selectable">{text}</pre>
      {data.byteLength > TEXT_LIMIT && <p className="muted small">{tr("Показано лише початок файлу.")}</p>}
    </div>
  );
}

function ImageView({ data, type, name, onShow, onError }: ViewProps) {
  const [url, setUrl] = useState("");
  const [zoom, setZoom] = useState<number | null>(null);
  const image = useRef<HTMLImageElement>(null);
  useEffect(() => {
    const next = URL.createObjectURL(new Blob([data], { type }));
    setUrl(next);
    return () => URL.revokeObjectURL(next);
  }, [data, type]);

  const report = () => {
    const { naturalWidth, clientWidth } = image.current!;
    if (naturalWidth) onShow({ zoom: clientWidth / naturalWidth, setZoom });
  };
  useEffect(() => {
    if (image.current?.complete) report();
    window.addEventListener("resize", report);
    return () => window.removeEventListener("resize", report);
    // Ширина на екрані залежить лише від масштабу й розміру вікна.
  }, [zoom]);

  return (
    <div className="image-view" tabIndex={-1}>
      {url && (
        <img
          ref={image}
          src={url}
          alt={name}
          className={zoom === null ? "fit" : undefined}
          style={zoom === null ? undefined : { width: image.current!.naturalWidth * zoom }}
          onLoad={report}
          onError={() => onError(tr("Не вдалося показати це зображення."))}
        />
      )}
    </div>
  );
}

function PdfView({ data, onShow, onError, onLink }: ViewProps) {
  const container = useRef<HTMLDivElement>(null);
  const events = useRef({ onShow, onError, onLink });
  events.current = { onShow, onError, onLink };
  useEffect(() => {
    let current = true;
    let pdf: PdfDocument | undefined;
    const open = async () => {
      // pdf.js великий, тож завантажується лише разом із першим PDF.
      const { openPdf } = await import("../lib/pdf");
      if (!current) return;
      pdf = openPdf(container.current!, data, {
        onChange: ({ page, pages, zoom }) =>
          current &&
          events.current.onShow({
            page,
            pages,
            zoom,
            setPage: (next) => pdf?.setPage(next),
            setZoom: (next) => pdf?.setZoom(next),
          }),
        onLink: (url) => events.current.onLink(url),
      });
      await pdf.ready;
      // Щоб сторінки одразу гортались клавішами.
      if (current) container.current!.focus();
    };
    open().catch((e) => current && events.current.onError(e instanceof Error ? e.message : String(e)));
    return () => {
      current = false;
      pdf?.close();
    };
  }, [data]);
  return (
    <div className="pdf-view" ref={container} tabIndex={-1}>
      <div className="pdfViewer" />
    </div>
  );
}
