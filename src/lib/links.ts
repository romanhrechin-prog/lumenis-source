import { api, type LinkTarget } from "./api";
import { useApp, useLinkTargets } from "./state";
import { tr } from "./i18n";

/** Де стоїть посилання: від цього залежить, яку з однойменних сторінок відкрити. */
export interface LinkContext {
  semester: number;
  subject: number | null;
}

/** Посилання `[[Назва]]` з відкритої сторінки на нотатки й теми. */
export function useLinks(from: LinkContext, openNote: (id: number, subject: number | null) => void) {
  const { visit, notify, refresh } = useApp();
  const targets = useLinkTargets();

  const find = (name: string): LinkTarget | undefined => {
    const wanted = name.toLowerCase();
    const closeness = (t: LinkTarget) =>
      from.subject !== null && t.subject_id === from.subject ? 0 : t.semester_id === from.semester ? 1 : 2;
    return targets
      .filter((t) => t.file.toLowerCase() === wanted || t.title.toLowerCase() === wanted)
      .sort((a, b) => closeness(a) - closeness(b))[0];
  };

  /** Відкриває сторінку. Якщо такої ще немає, створює нотатку, як в Obsidian. */
  const open = async (link: string) => {
    const name = link.split("#")[0].trim();
    if (!name) return;
    try {
      const target = find(name);
      if (target?.topic_id) {
        await visit(target.semester_id, {
          screen: "subjects",
          subject: target.subject_id!,
          tab: "topics",
          topic: target.topic_id,
        });
      } else if (target?.note_id) {
        openNote(target.note_id, target.subject_id);
      } else {
        const id = await api.createNote(from.semester, { title: name, subject_id: from.subject, tags: [] });
        await refresh();
        notify(tr("Створено нотатку «{0}».", name));
        openNote(id, from.subject);
      }
    } catch (e) {
      notify(String(e));
    }
  };

  return { targets, open };
}
