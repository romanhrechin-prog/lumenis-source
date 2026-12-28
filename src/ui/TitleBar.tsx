import { getCurrentWindow } from "@tauri-apps/api/window";
import { ChevronDown, ChevronUp, Diamond, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { tr } from "../lib/i18n";

const holds = (box: DOMRect, e: MouseEvent) =>
  e.clientX >= box.left && e.clientX < box.right && e.clientY >= box.top && e.clientY < box.bottom;

/** Верхня смужка замість системної рамки: за неї тягнуть вікно, праворуч його кнопки. */
export function TitleBar({ color }: { color?: number }) {
  const [maximized, setMaximized] = useState(false);
  const bar = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const current = getCurrentWindow();
    const check = async () => {
      const [maximized, fullscreen] = await Promise.all([current.isMaximized(), current.isFullscreen()]);
      setMaximized(maximized);
      // Кути заокруглені, лише коли вікно не займає весь екран: див. base.css.
      document.documentElement.toggleAttribute("data-floating", !maximized && !fullscreen);
    };
    check();
    const listening = current.onResized(check);
    return () => void listening.then((stop) => stop());
  }, []);

  // Відкритий dialog забирає всі кліки собі, а вікно все одно має рухатися й закриватися.
  useEffect(() => {
    const press = (e: MouseEvent) => {
      const dialog = e.target;
      if (!(dialog instanceof HTMLDialogElement) || e.button !== 0) return;
      if (e.clientY >= bar.current!.getBoundingClientRect().bottom || holds(dialog.getBoundingClientRect(), e)) return;
      e.stopPropagation();
      e.preventDefault();
      const button = [...bar.current!.querySelectorAll("button")].find((b) => holds(b.getBoundingClientRect(), e));
      if (e.type === "click") button?.click();
      else if (!button && e.detail === 2) getCurrentWindow().toggleMaximize();
      else if (!button) getCurrentWindow().startDragging();
    };
    document.addEventListener("mousedown", press, true);
    document.addEventListener("click", press, true);
    return () => {
      document.removeEventListener("mousedown", press, true);
      document.removeEventListener("click", press, true);
    };
  }, []);

  const resize = maximized ? tr("Відновити розмір") : tr("Розгорнути на весь екран");
  return (
    <div ref={bar} className="titlebar" data-tauri-drag-region data-color={color}>
      <button aria-label={tr("Згорнути")} title={tr("Згорнути")} onClick={() => getCurrentWindow().minimize()}>
        <ChevronDown size={17} />
      </button>
      <button aria-label={resize} title={resize} onClick={() => getCurrentWindow().toggleMaximize()}>
        {maximized ? <Diamond size={13} /> : <ChevronUp size={17} />}
      </button>
      <button className="close" aria-label={tr("Закрити Lumenis")} title={tr("Закрити")} onClick={() => getCurrentWindow().close()}>
        <span>
          <X size={12} strokeWidth={2.6} />
        </span>
      </button>
    </div>
  );
}
