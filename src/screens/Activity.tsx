/** Графік активності: стовпчик — тиждень, клітинка — день, як на GitHub. */
import { useLayoutEffect, useRef, useState } from "react";
import type { ActiveDay } from "../lib/api";
import { addDays, dayMonth, monthName, today, weekdayName, weekStart } from "../lib/dates";
import { duration, filesCount, tasksCount } from "../lib/labels";
import { useActivity } from "../lib/state";
import { plural, tr } from "../lib/i18n";

/** Клітинка з проміжком; розміри ті самі, що в daily.css. */
const STEP = 18;
const WEEKDAYS = 36;
const YEAR = 53;

/** Скільки всього зроблено → насиченість від 0 до 4. */
function level(day?: ActiveDay): number {
  const count = day ? day.sessions + day.tasks + day.pages + day.works : 0;
  return [1, 2, 4, 6].filter((limit) => count >= limit).length;
}

function describe(date: string, day?: ActiveDay): string {
  const parts = day && [
    day.sessions > 0 && tr("{0} у фокусі", duration(day.seconds)),
    day.tasks > 0 && tr("виконано {0}", tasksCount(day.tasks)),
    day.pages > 0 && plural(day.pages, "сторінка конспекту", "сторінки конспекту", "сторінок конспекту"),
    day.works > 0 && tr("додано {0}", filesCount(day.works)),
  ];
  return `${dayMonth(date)}: ${(parts && parts.filter(Boolean).join(" · ")) || tr("без активності")}`;
}

export function Activity() {
  const now = today();
  const ref = useRef<HTMLDivElement>(null);
  const [weeks, setWeeks] = useState(26);
  useLayoutEffect(() => {
    const fit = () => setWeeks(Math.max(8, Math.min(YEAR, Math.floor((ref.current!.clientWidth - WEEKDAYS) / STEP))));
    fit();
    const resized = new ResizeObserver(fit);
    resized.observe(ref.current!);
    return () => resized.disconnect();
  }, []);

  const last = weekStart(now);
  const days = useActivity(addDays(last, -7 * (YEAR - 1)), now);
  const found = new Map(days.map((d) => [d.date, d]));
  const columns = Array.from({ length: weeks }, (_, i) => addDays(last, 7 * (i + 1 - weeks)));
  const active = days.filter((d) => d.date >= columns[0]).length;
  const month = (date: string) => date.slice(0, 7);

  return (
    <section className="activity" ref={ref}>
      <div className="section-title">
        <h2>{tr("Активність навчання")}</h2>
        <span className="muted">{active > 0 && plural(active, "активний день", "активні дні", "активних днів")}</span>
      </div>
      <div className="activity-grid" role="img" aria-label={tr("Активних днів на графіку: {0}", active)}>
        <div className="activity-week small muted">
          <span />
          {Array.from({ length: 7 }, (_, i) => (
            <span key={i}>{i % 2 === 0 && weekdayName(addDays(last, i))}</span>
          ))}
        </div>
        {columns.map((start, i) => {
          // Назва місяця стоїть над першим його тижнем; у перших двох стовпчиках вона могла б налізти на наступну.
          const named = i > 0 ? month(start) !== month(columns[i - 1]) : month(columns[2]) === month(start);
          return (
            <div key={start} className="activity-week">
              <span className={month(start) === month(now) ? "small" : "small muted"}>{named && monthName(start)}</span>
              {Array.from({ length: 7 }, (_, n) => {
                const date = addDays(start, n);
                if (date > now) return <i key={n} />;
                const day = found.get(date);
                return <i key={n} data-level={level(day)} title={describe(date, day)} />;
              })}
            </div>
          );
        })}
      </div>
      <div className="activity-legend small muted">
        {tr("Менше")}
        {[0, 1, 2, 3, 4].map((n) => (
          <i key={n} data-level={n} />
        ))}
        {tr("Більше")}
      </div>
    </section>
  );
}
