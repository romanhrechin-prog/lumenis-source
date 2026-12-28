import { getCurrentWebview } from "@tauri-apps/api/webview";
import { useEffect, useRef } from "react";

/** Місце, де з перетягнутих файлів виходить нове завдання. Приймає їх App на будь-якому екрані. */
export const newTaskZone = (subject: number, topic?: number) => `new-task:${subject}:${topic ?? ""}`;

/**
 * Файли, перетягнуті з файлового менеджера на елемент з атрибутом `data-drop`.
 * Tauri перехоплює їх раніше за браузер і дає шляхи на диску, тож звичайні події
 * drag-and-drop тут не спрацьовують.
 */
export function useFileDrop(onDrop: (zone: string, paths: string[]) => void) {
  const handler = useRef(onDrop);
  handler.current = onDrop;
  useEffect(() => {
    let over: HTMLElement | null = null;
    const highlight = (next: HTMLElement | null) => {
      if (next === over) return;
      over?.removeAttribute("data-over");
      next?.setAttribute("data-over", "");
      over = next;
    };
    const listening = getCurrentWebview().onDragDropEvent(({ payload }) => {
      if (payload.type === "leave") return highlight(null);
      // У Linux координати вже в пікселях CSS, хоч тип і називається PhysicalPosition.
      const { x, y } = payload.position;
      const zone = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-drop]") ?? null;
      if (payload.type !== "drop") return highlight(zone);
      highlight(null);
      if (zone && payload.paths.length) handler.current(zone.dataset.drop!, payload.paths);
    });
    return () => {
      highlight(null);
      listening.then((stop) => stop());
    };
  }, []);
}
