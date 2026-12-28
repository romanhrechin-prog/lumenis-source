/** Перегляд PDF на основі pdf.js. Модуль завантажується окремо від решти застосунку. */
// Спершу бібліотека: переглядач бере її з глобальної змінної.
import * as pdfjs from "pdfjs-dist/legacy/build/pdf.mjs";
import worker from "pdfjs-dist/legacy/build/pdf.worker.min.mjs?url";
import { EventBus, PDFLinkService, PDFViewer } from "pdfjs-dist/legacy/web/pdf_viewer.mjs";
import "pdfjs-dist/legacy/web/pdf_viewer.css";
import { tr } from "./i18n";

pdfjs.GlobalWorkerOptions.workerSrc = worker;

export interface PdfDocument {
  ready: Promise<void>;
  setPage: (page: number) => void;
  /** `null` — за шириною вікна. */
  setZoom: (zoom: number | null) => void;
  close: () => void;
}

const FIT = "page-width";

function explain(error: unknown): Error {
  const name = error instanceof Error ? error.name : "";
  if (name === "PasswordException") return new Error(tr("Цей PDF захищено паролем."));
  if (name === "InvalidPDFException") return new Error(tr("Файл пошкоджено, або це не PDF."));
  return new Error(tr("Не вдалося показати PDF: {0}", error instanceof Error ? error.message : error));
}

export function openPdf(
  container: HTMLDivElement,
  data: ArrayBuffer,
  on: {
    onChange: (state: { page: number; pages: number; zoom: number }) => void;
    onLink: (url: string) => void;
  },
): PdfDocument {
  const closing = new AbortController();
  const { signal } = closing;
  const eventBus = new EventBus();
  const linkService = new PDFLinkService({ eventBus });
  const viewer = new PDFViewer({
    container,
    eventBus,
    linkService,
    // Без полів форм: заповнене однаково ніде не збереглося б.
    annotationMode: pdfjs.AnnotationMode.ENABLE,
    // Є в бібліотеці, але бракує в її типах.
    ...({ abortSignal: signal } as object),
  });
  linkService.setViewer(viewer);

  const base = new URL("pdfjs/", document.baseURI).href;
  const task = pdfjs.getDocument({
    // pdf.js забирає масив собі, а React у режимі розробки відкриває файл двічі.
    data: new Uint8Array(data.slice(0)),
    cMapUrl: `${base}cmaps/`,
    standardFontDataUrl: `${base}standard_fonts/`,
    wasmUrl: `${base}wasm/`,
    iccUrl: `${base}iccs/`,
  });

  const report = () =>
    on.onChange({ page: viewer.currentPageNumber, pages: viewer.pagesCount, zoom: viewer.currentScale });
  eventBus.on("pagesinit", () => {
    viewer.currentScaleValue = FIT;
    report();
  });
  eventBus.on("pagechanging", report);
  eventBus.on("scalechanging", report);

  // Посилання із сайту відкриває браузер, а не вікно Lumenis.
  container.addEventListener(
    "click",
    (e) => {
      const link = (e.target as Element).closest?.<HTMLAnchorElement>("a[href]");
      if (!link || !/^(https?|mailto):/.test(link.href)) return;
      e.preventDefault();
      e.stopPropagation();
      on.onLink(link.href);
    },
    { capture: true, signal },
  );
  window.addEventListener(
    "resize",
    () => {
      if (viewer.pagesCount && viewer.currentScaleValue === FIT) viewer.currentScaleValue = FIT;
    },
    { signal },
  );

  return {
    ready: task.promise.then(
      (pdf) => {
        if (signal.aborted) return;
        viewer.setDocument(pdf);
        linkService.setDocument(pdf);
      },
      (e) => {
        if (!signal.aborted) throw explain(e);
      },
    ),
    setPage: (page) => {
      if (page >= 1 && page <= viewer.pagesCount) viewer.currentPageNumber = page;
    },
    setZoom: (zoom) => {
      viewer.currentScaleValue = zoom === null ? FIT : String(zoom);
    },
    close: () => {
      closing.abort();
      // Типи не знають, що документ можна прибрати.
      viewer.setDocument(null as never);
      linkService.setDocument(null);
      void task.destroy();
    },
  };
}
