import { Bell as BellIcon } from "lucide-react";
import { useEffect } from "react";
import { usePopover } from ".";
import { api, type Reminder } from "../lib/api";
import { daysBetween, dayMonth, today } from "../lib/dates";
import { kindName } from "../lib/labels";
import { useAction, useApp } from "../lib/state";
import { tr } from "../lib/i18n";

function when(r: Reminder): string {
  const days = daysBetween(today(), r.due_date);
  const day = days === 0 ? tr("сьогодні") : days === 1 ? tr("завтра") : dayMonth(r.due_date);
  const moment = r.due_time ? `${day}, ${r.due_time}` : day;
  return r.overdue ? tr("прострочено · {0}", moment) : tr("здати {0}", moment);
}

/** Дзвіник у шапці: завдання, про які вже час нагадати, і прострочені. */
export function Bell() {
  const { reminders, background, visit, notify } = useApp();
  const act = useAction();
  const { open, setOpen, ref } = usePopover();
  const unread = reminders.filter((r) => r.unread).length;

  // Позначки зникають, коли список закривають: доки він відкритий, видно, що нове.
  useEffect(() => {
    if (!open) return;
    return () => void act(api.markRemindersSeen);
    // act новий щоразу, а важливий лише момент закриття
  }, [open]);

  const show = async (r: Reminder) => {
    setOpen(false);
    try {
      await visit(r.semester_id, { screen: "subjects", subject: r.subject_id, task: r.task_id });
    } catch (e) {
      notify(String(e));
    }
  };

  return (
    <div className="popover" ref={ref}>
      <button
        className="button icon plain bell"
        aria-expanded={open}
        aria-label={unread ? tr("Нагадування, нових: {0}", unread) : tr("Нагадування")}
        onClick={() => setOpen(!open)}
      >
        <BellIcon size={20} />
        {unread > 0 && <span className="bell-count">{unread}</span>}
      </button>
      {open && (
        <div className="reminders">
          <h2>{tr("Нагадування")}</h2>
          {reminders.length === 0 && (
            <p className="muted">{tr("Поки тихо. Тут з'являться завдання, які скоро здавати.")}</p>
          )}
          <ul className="rows">
            {reminders.map((r) => (
              <li key={r.task_id}>
                <button onClick={() => show(r)} data-color={r.color}>
                  <span className="dot" />
                  <span className="grow">
                    <div>{r.title}</div>
                    <div className="muted small ellipsis">
                      {r.subject} · {kindName(r.subject_kind).short}
                    </div>
                    <div className={r.overdue ? "error small" : "secondary small"}>{when(r)}</div>
                  </span>
                  {r.unread && <span className="unread" title={tr("Нове")} />}
                </button>
              </li>
            ))}
          </ul>
          {!background && (
            <p className="muted small">
              {tr("Коли Lumenis закрито, системні сповіщення не приходять.")}{" "}
              <button
                className="link"
                onClick={() =>
                  act(async () => {
                    await api.setBackground(true);
                    notify(tr("Готово: Lumenis нагадуватиме й тоді, коли його закрито. Вимкнути можна в Налаштуваннях."));
                  })
                }
              >
                <u>{tr("Увімкнути")}</u>
              </button>
            </p>
          )}
        </div>
      )}
    </div>
  );
}
