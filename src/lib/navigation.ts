import { useCallback, useEffect, useRef, useState } from "react";
import type { Semester, Subject } from "./api";
import { startScreen } from "./language";
import type { Route, Screen } from "./state";

const START = startScreen();

/** Скільки переходів пам'ятати. */
const LIMIT = 100;

interface Place {
  route: Route;
  /** Семестр, у якому це було відкрито: предмети й нотатки в кожному свої. */
  semester?: number;
  /** Номер переходу: той самий екран, відкритий ще раз, починає спочатку. */
  step: number;
}

const same = (a: Route, b: Route) => JSON.stringify(a) === JSON.stringify(b);
const TEXT = "input:not([type=checkbox]), textarea, [contenteditable=true]";

/**
 * Що відкрито й куди веде «назад» і «вперед»: бокові кнопки миші та Esc. Обидва спершу
 * закривають відкрите вікно чи меню, а Esc ще й виходить із поля, у якому пишуть.
 */
export function useNavigation(app: {
  active?: number;
  semesters: Semester[] | null;
  subjects: Subject[];
  activate: (semester: number) => Promise<void>;
  notify: (message: string) => void;
}) {
  const [{ places, index }, setHistory] = useState<{ places: Place[]; index: number }>({
    places: [{ route: { screen: START }, step: 0 }],
    index: 0,
  });
  const steps = useRef(0);
  const moving = useRef(false);
  const latest = useRef({ ...app, places, index });
  latest.current = { ...app, places, index };

  const go = useCallback((to: Screen | Route, replace = false) => {
    const route = typeof to === "string" ? { screen: to } : to;
    const step = ++steps.current;
    setHistory(({ places, index }) => {
      const place = { route, semester: latest.current.active, step };
      if (replace || same(route, places[index].route)) return { places: places.with(index, place), index };
      const next = [...places.slice(0, index + 1), place].slice(-LIMIT);
      return { places: next, index: next.length - 1 };
    });
  }, []);

  const remember = useCallback((route: Route) => {
    setHistory((history) => {
      const { places, index } = history;
      const place = places[index];
      if (place.route.screen !== route.screen || same(place.route, route)) return history;
      return { places: places.with(index, { ...place, route }), index };
    });
  }, []);

  useEffect(() => {
    /** Предмет або семестр могли тим часом видалити. */
    const exists = ({ route, semester }: Place) => {
      const { active, semesters, subjects } = latest.current;
      if (semester && semester !== active) return !!semesters?.some((s) => s.id === semester);
      return !route.subject || subjects.some((s) => s.id === route.subject);
    };
    const travel = async (delta: 1 | -1) => {
      const { places, index, active, activate, notify } = latest.current;
      let target = index + delta;
      while (places[target] && !exists(places[target])) target += delta;
      const place = places[target];
      if (!place || moving.current) return;
      moving.current = true;
      // Назва й теги зберігаються, коли поле втрачає фокус.
      (document.activeElement as HTMLElement | null)?.blur();
      try {
        if (place.semester && place.semester !== active) await activate(place.semester);
        setHistory((history) => ({ ...history, index: target }));
      } catch (e) {
        notify(String(e));
      }
      moving.current = false;
    };

    const press = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.repeat || e.isComposing || e.defaultPrevented) return;
      // Вікно закриється саме.
      if (document.querySelector("dialog[open]")) return;
      const focused = document.activeElement as HTMLElement | null;
      if (focused?.matches(TEXT)) focused.blur();
      else travel(-1);
    };
    const click = (e: MouseEvent) => {
      if (e.button !== 3 && e.button !== 4) return;
      e.preventDefault();
      const back = e.button === 3;
      const dialog = [...document.querySelectorAll("dialog[open]")].pop();
      if (dialog) {
        if (back) dialog.dispatchEvent(new Event("cancel", { cancelable: true }));
        return;
      }
      // Відкрите меню забирає Esc собі.
      const escape = new KeyboardEvent("keydown", { key: "Escape", cancelable: true });
      if (back && !document.dispatchEvent(escape)) return;
      travel(back ? -1 : 1);
    };
    // window, а не document: меню мають отримати Esc раніше.
    window.addEventListener("keydown", press);
    window.addEventListener("mouseup", click);
    return () => {
      window.removeEventListener("keydown", press);
      window.removeEventListener("mouseup", click);
    };
  }, []);

  return { ...places[index], go, remember };
}
