import { ChevronDown, ChevronLeft, ChevronRight } from "lucide-react";
import { useState } from "react";
import { usePopover } from ".";
import { addMonths, monthTitle, monthWeeks, parse, today, weekdayName } from "../lib/dates";
import type { Subject } from "../lib/api";
import { subjectLabel } from "../lib/labels";
import { useApp, useEvents } from "../lib/state";
import { tr } from "../lib/i18n";

/**
 * Кнопка в шапці з міні-календарем: день відкриває великий календар. Крапками позначено
 * дні із заняттями: на сторінці предмета — лише його, на решті — усіма.
 */
export function CalendarButton({ subject }: { subject?: Subject }) {
  const { open, setOpen, ref } = usePopover();
  return (
    <div className="popover" ref={ref}>
      <button className="button" aria-expanded={open} onClick={() => setOpen(!open)}>
        {tr("Календар")} <ChevronDown size={15} />
      </button>
      {open && <MiniCalendar subject={subject} />}
    </div>
  );
}

function MiniCalendar({ subject }: { subject?: Subject }) {
  const { go } = useApp();
  const now = today();
  const [month, setMonth] = useState(now);
  const weeks = monthWeeks(month);
  const days = weeks.flat();
  const events = useEvents(days[0], days[days.length - 1]);
  const busy = new Set(events.filter((e) => !subject || e.subject_id === subject.id).map((e) => e.date));
  return (
    <div className="mini-calendar">
      <div className="mini-head">
        <button className="button icon" aria-label={tr("Попередній місяць")} onClick={() => setMonth(addMonths(month, -1))}>
          <ChevronLeft size={15} />
        </button>
        <strong>{monthTitle(month)}</strong>
        <button className="button icon" aria-label={tr("Наступний місяць")} onClick={() => setMonth(addMonths(month, 1))}>
          <ChevronRight size={15} />
        </button>
      </div>
      {subject && <p className="muted small ellipsis mini-subject">{tr("Лише {0}", subjectLabel(subject.name, subject.kind))}</p>}
      <div className="mini-days">
        {weeks[0].map((d) => (
          <span key={d} className="muted small">
            {weekdayName(d)}
          </span>
        ))}
        {days.map((d) => {
          const classes = [d === now && "today", d.slice(0, 7) !== month.slice(0, 7) && "outside", busy.has(d) && "busy"];
          return (
            <button
              key={d}
              className={classes.filter(Boolean).join(" ")}
              onClick={() => go({ screen: "calendar", date: d })}
            >
              {parse(d).getDate()}
            </button>
          );
        })}
      </div>
      <button className="link small center" onClick={() => go("calendar")}>
        {tr("Відкрити календар")}
      </button>
    </div>
  );
}
