import { useEffect, useState } from "react";
import type { Timer } from "./api";

/** Стан таймера на момент `at` за годинником сторінки. Сам відлік іде поза інтерфейсом. */
export interface TimerState extends Timer {
  at: number;
}

const elapsed = (t: TimerState) =>
  Math.min(t.planned, t.elapsed + (t.running ? (performance.now() - t.at) / 1000 : 0));

/** Скільки секунд лишилося, оновлюється сам. */
export function useRemaining(timer: TimerState | null): number {
  const [, tick] = useState(0);
  useEffect(() => {
    if (!timer?.running) return;
    const interval = window.setInterval(() => tick((n) => n + 1), 250);
    return () => clearInterval(interval);
  }, [timer]);
  return timer ? timer.planned - elapsed(timer) : 0;
}

/** 2205 → «36:45» */
export function countdown(seconds: number): string {
  const whole = Math.ceil(seconds);
  return [Math.floor(whole / 60), whole % 60].map((n) => String(n).padStart(2, "0")).join(":");
}
