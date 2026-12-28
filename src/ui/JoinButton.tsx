import { useState } from "react";
import { api, type CalendarEvent } from "../lib/api";
import { useApp } from "../lib/state";
import { tr } from "../lib/i18n";

/** Вхід на онлайн-заняття. Кімнату вибираємо в момент натискання: викладач міг щойно її створити. */
export function JoinButton({ event }: { event: CalendarEvent }) {
  const { subjects, notify } = useApp();
  const [busy, setBusy] = useState(false);
  if (event.rooms.length === 0 && !(event.online && event.synced)) return null;

  const join = async () => {
    setBusy(true);
    try {
      const room = event.synced ? await api.moodleRoom(event.id) : event.rooms[0];
      const course = subjects.find((s) => s.id === event.subject_id)?.url;
      if (room) {
        await api.openUrl(room.url);
      } else {
        notify(tr("Викладач ще не створив кімнату для цього заняття."));
        if (course) await api.openUrl(course);
      }
    } catch (e) {
      notify(String(e));
    }
    setBusy(false);
  };
  return (
    <button className="button primary" disabled={busy} title={event.rooms[0]?.name || undefined} onClick={join}>
      {busy ? tr("Шукаю кімнату…") : tr("Підключитись")}
    </button>
  );
}
