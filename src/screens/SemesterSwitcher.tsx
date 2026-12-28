import { Check, ChevronDown, GraduationCap } from "lucide-react";
import { useState } from "react";
import { semesterWeek, short, today } from "../lib/dates";
import { type Screen, useApp } from "../lib/state";
import { usePopover } from "../ui";
import { SemesterDialog } from "./SemesterDialog";
import { tr } from "../lib/i18n";

export function SemesterSwitcher({ screen }: { screen: Screen }) {
  const { semester, semesters, refresh, visit, notify } = useApp();
  const { open, setOpen, ref } = usePopover();
  const [creating, setCreating] = useState(false);
  const { current, total } = semesterWeek(semester, today());

  const activate = async (id: number) => {
    setOpen(false);
    try {
      await visit(id, { screen });
    } catch (e) {
      notify(String(e));
    }
  };

  return (
    <div className="semester" ref={ref}>
      <button className="semester-current" aria-expanded={open} title={semester.name} onClick={() => setOpen(!open)}>
        <GraduationCap className="semester-icon" size={20} strokeWidth={1.8} />
        <span className="semester-row">
          <span className="ellipsis">{semester.name}</span>
          <ChevronDown size={16} />
        </span>
        <span className="semester-week secondary small">
          {tr("{0}тиждень {1} з {2}", semester.program && `${semester.program} · `, current, total)}
        </span>
        <div className="progress">
          <span style={{ width: `${(current / total) * 100}%` }} />
        </div>
      </button>
      {open && (
        <div className="menu" role="menu">
          {semesters.map((s) => (
            <button key={s.id} role="menuitemradio" aria-checked={s.active} onClick={() => activate(s.id)}>
              <span className="grow">
                <div className="ellipsis">{s.name}</div>
                <div className="muted small">
                  {short(s.start_date)} – {short(s.end_date)}
                </div>
              </span>
              {s.active && <Check size={16} />}
            </button>
          ))}
          <hr />
          <button
            role="menuitem"
            onClick={() => {
              setOpen(false);
              setCreating(true);
            }}
          >
            {tr("+ Новий семестр")}
          </button>
        </div>
      )}
      {creating && <SemesterDialog onSaved={refresh} onClose={() => setCreating(false)} />}
    </div>
  );
}
