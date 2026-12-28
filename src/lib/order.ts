import { type PointerEvent as Pressed, useLayoutEffect, useRef, useState } from "react";
import { still } from "./motion";

/** Рух, з якого натискання стає перетягуванням. */
const START = 6;
/** Відстань до краю, на якій список сам прокручується. */
const EDGE = 60;

interface Drag {
  id: number;
  element: HTMLElement;
  /** Де елемент узяли відносно його лівого верхнього кута. */
  grip: { x: number; y: number };
  from: { x: number; y: number };
  moving: boolean;
}

/** Переносить `id` на місце `target`. */
export function moved(ids: number[], id: number, target: number): number[] {
  const to = ids.indexOf(target);
  const rest = ids.filter((x) => x !== id);
  return [...rest.slice(0, to), id, ...rest.slice(to)];
}

/**
 * Перетягування плиток мишею. Звичайні події drag-and-drop тут не діють: їх перехоплює Tauri,
 * щоб приймати файли з файлового менеджера.
 *
 * `group` ділить плитки на частини, між якими переносити не можна. Поверненим треба
 * позначити контейнер і кожну плитку.
 */
export function useTileOrder(
  ids: number[],
  group: (id: number) => unknown,
  onChange: (ids: number[]) => Promise<void>,
) {
  const list = useRef<HTMLDivElement>(null);
  /** Порядок під час перетягування й поки його записують. */
  const [draft, setDraft] = useState<number[] | null>(null);
  const [held, setHeld] = useState<number | null>(null);
  const places = useRef(new Map<HTMLElement, { x: number; y: number }>());
  const order = draft ?? ids;
  const latest = useRef({ order, group, onChange });
  latest.current = { order, group, onChange };
  const drag = useRef<Drag | null>(null);

  // Решта плиток переїжджає на нові місця плавно.
  useLayoutEffect(() => {
    const before = places.current;
    places.current = new Map();
    if (!list.current || held === null) return;
    for (const tile of list.current.children as Iterable<HTMLElement>) {
      const place = { x: tile.offsetLeft, y: tile.offsetTop };
      const old = before.get(tile);
      places.current.set(tile, place);
      if (!old || tile === drag.current?.element || still() || (old.x === place.x && old.y === place.y)) continue;
      tile.animate([{ transform: `translate(${old.x - place.x}px, ${old.y - place.y}px)` }, { transform: "none" }], {
        duration: 200,
        easing: "cubic-bezier(0.2, 0.7, 0.2, 1)",
      });
    }
  });

  const press = (id: number) => (e: Pressed<HTMLElement>) => {
    if (e.button !== 0 || e.pointerType === "touch" || drag.current) return;
    const element = e.currentTarget;
    const box = element.getBoundingClientRect();
    const start = latest.current.order;
    drag.current = {
      id,
      element,
      grip: { x: e.clientX - box.left, y: e.clientY - box.top },
      from: { x: e.clientX, y: e.clientY },
      moving: false,
    };
    let pointer = { x: e.clientX, y: e.clientY };
    let frame = 0;

    /** Плитка їде за вказівником, хоч би де вона тепер стояла в сітці. */
    const follow = () => {
      const { element, grip } = drag.current!;
      const box = list.current!.getBoundingClientRect();
      const parent = list.current!;
      const x = pointer.x - grip.x - (box.left + element.offsetLeft - parent.offsetLeft);
      const y = pointer.y - grip.y - (box.top + element.offsetTop - parent.offsetTop);
      element.style.transform = `translate(${x}px, ${y}px)`;
    };
    const step = () => {
      const scroller = list.current?.closest<HTMLElement>(".page");
      if (!scroller || !drag.current) return;
      const { top, bottom } = scroller.getBoundingClientRect();
      if (pointer.y < top + EDGE) scroller.scrollTop -= 10;
      else if (pointer.y > bottom - EDGE) scroller.scrollTop += 10;
      follow();
      frame = requestAnimationFrame(step);
    };
    const move = (event: PointerEvent) => {
      const now = drag.current!;
      pointer = { x: event.clientX, y: event.clientY };
      if (!now.moving) {
        if (Math.hypot(pointer.x - now.from.x, pointer.y - now.from.y) < START) return;
        now.moving = true;
        setHeld(id);
        setDraft(start);
        frame = requestAnimationFrame(step);
      }
      follow();
      const box = list.current!.getBoundingClientRect();
      const { order, group } = latest.current;
      const tiles = [...list.current!.children] as HTMLElement[];
      const at = tiles.findIndex((tile) => {
        const left = box.left + tile.offsetLeft - list.current!.offsetLeft;
        const top = box.top + tile.offsetTop - list.current!.offsetTop;
        return (
          pointer.x >= left &&
          pointer.x < left + tile.offsetWidth &&
          pointer.y >= top &&
          pointer.y < top + tile.offsetHeight
        );
      });
      const target = order[at];
      if (target !== undefined && target !== id && group(target) === group(id)) setDraft(moved(order, id, target));
    };
    const finish = async (save: boolean) => {
      const { element, moving } = drag.current!;
      drag.current = null;
      cancelAnimationFrame(frame);
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", drop);
      window.removeEventListener("pointercancel", cancel);
      window.removeEventListener("blur", cancel);
      window.removeEventListener("keydown", key, true);
      if (!moving) return;
      const lifted = element.style.transform;
      element.style.transform = "";
      if (!still())
        element.animate([{ transform: lifted }, { transform: "none" }], { duration: 160, easing: "ease-out" });
      // Після перетягування браузер надсилає ще й натискання: предмет від нього відкриватися не повинен.
      const swallow = (event: Event) => {
        event.stopPropagation();
        event.preventDefault();
      };
      window.addEventListener("click", swallow, { capture: true, once: true });
      window.setTimeout(() => window.removeEventListener("click", swallow, true), 50);
      setHeld(null);
      const { order, onChange } = latest.current;
      if (save && order.some((x, i) => x !== start[i])) await onChange(order);
      setDraft(null);
    };
    const drop = () => finish(true);
    const cancel = () => finish(false);
    const key = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || !drag.current?.moving) return;
      event.stopPropagation();
      event.preventDefault();
      cancel();
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", drop);
    window.addEventListener("pointercancel", cancel);
    window.addEventListener("blur", cancel);
    window.addEventListener("keydown", key, true);
  };
  return { list, order, held, press };
}
