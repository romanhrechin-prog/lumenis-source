import { type RefObject, useLayoutEffect, useRef } from "react";

/** Користувач міг вимкнути анімації в системі. */
export const still = () => matchMedia("(prefers-reduced-motion: reduce)").matches;

/**
 * Плавне зникнення. React прибирає елемент одразу, тож зникає його нерухома копія:
 * закриття нічого не чекає, і натиснути на неї не можна.
 */
export function useLeave(ref: RefObject<HTMLElement | null>, to: PropertyIndexedKeyframes) {
  useLayoutEffect(() => {
    const element = ref.current!;
    return () => {
      if (still()) return;
      const { left, top, width, height } = element.getBoundingClientRect();
      const { display, flexDirection } = getComputedStyle(element);
      const ghost = element.cloneNode(true) as HTMLElement;
      copyState(element, ghost);
      const modal = element instanceof HTMLDialogElement;
      ghost.removeAttribute("open");
      ghost.inert = true;
      const shade = document.createElement("div");
      shade.className = "leaving-shade";
      Object.assign(ghost.style, {
        position: "fixed", display, flexDirection, margin: "0", maxWidth: "none", maxHeight: "none", transform: "none",
        zIndex: "30", pointerEvents: "none", animation: "none",
        left: `${left}px`, top: `${top}px`, width: `${width}px`, height: `${height}px`,
      });
      // У режимі розробки React знімає й повертає ефекти, а елемент лишається на місці.
      queueMicrotask(() => {
        if (element.isConnected) return;
        const timing: KeyframeAnimationOptions = { duration: 140, easing: "ease-in", fill: "forwards" };
        if (modal) {
          document.body.append(shade);
          shade.animate({ opacity: 0 }, timing).onfinish = () => shade.remove();
        }
        document.body.append(ghost);
        ghost.animate(to, timing).onfinish = () => ghost.remove();
      });
    };
  }, []);
}

/** Те, чого cloneNode не копіює: введене в поля, намальоване й прокручене. */
function copyState(from: HTMLElement, to: HTMLElement) {
  const copies = to.querySelectorAll<HTMLElement>("*");
  const scrolled: [HTMLElement, number][] = [];
  from.querySelectorAll<HTMLElement>("*").forEach((source, i) => {
    const copy = copies[i];
    if (source instanceof HTMLCanvasElement && source.width) {
      (copy as HTMLCanvasElement).getContext("2d")?.drawImage(source, 0, 0);
    } else if (source instanceof HTMLTextAreaElement || source instanceof HTMLSelectElement) {
      (copy as HTMLTextAreaElement).value = source.value;
    }
    if (source.scrollTop) scrolled.push([copy, source.scrollTop]);
  });
  // Прокрутка діє лише для елемента на сторінці.
  if (scrolled.length) requestAnimationFrame(() => scrolled.forEach(([copy, top]) => (copy.scrollTop = top)));
}

/** Новий вміст того самого елемента з'являється з боку, куди гортають. `order` порівнює місця. */
export function useSlide(ref: RefObject<HTMLElement | null>, key: string, order: string) {
  const last = useRef({ key, order });
  useLayoutEffect(() => {
    const previous = last.current;
    last.current = { key, order };
    if (previous.key === key || still()) return;
    const from = order === previous.order ? 0 : order > previous.order ? 18 : -18;
    ref.current?.animate(
      [{ opacity: 0, transform: `translateX(${from}px)` }, { opacity: 1, transform: "none" }],
      { duration: 220, easing: "cubic-bezier(0.2, 0.7, 0.2, 1)" },
    );
  }, [key, order]);
}
