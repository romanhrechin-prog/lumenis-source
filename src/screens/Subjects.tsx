import { ArrowLeft, ArrowRight, Pin, PinOff } from "lucide-react";
import { type PointerEvent, useState } from "react";
import { api, type Subject } from "../lib/api";
import { ago, short } from "../lib/dates";
import { kindName, lessonsCount, subjectsCount, tasksCount } from "../lib/labels";
import { moved, useTileOrder } from "../lib/order";
import { useAction, useApp } from "../lib/state";
import { ContextMenu, Empty, type MenuPoint, menuPoint, PageHeader, Segmented } from "../ui";
import { SubjectDialog } from "./SubjectDialog";
import { tr } from "../lib/i18n";

type Filter = "all" | "lab" | "lecture" | "exercise" | "rest";

const filters = (): [Filter, string][] => [
  ["all", tr("Всі")],
  ...(["lab", "lecture", "exercise"] as const).map((kind): [Filter, string] => [kind, kindName(kind).many]),
  ["rest", kindName("other").many],
];

function matches(subject: Subject, filter: Filter): boolean {
  if (filter === "all") return true;
  if (filter === "rest") return !["lab", "lecture", "exercise"].includes(subject.kind);
  return subject.kind === filter;
}

/** `recent` — вигляд для Головної: коли змінено й скільки тем пройдено. */
export function SubjectTile(props: {
  subject: Subject;
  recent?: boolean;
  /** Плитку зараз перетягують. */
  held?: boolean;
  onPress?: (e: PointerEvent<HTMLElement>) => void;
  /** Поміняти місцями з сусідньою; `undefined` — далі нікуди. */
  onEarlier?: () => void;
  onLater?: () => void;
}) {
  const { subject, recent } = props;
  const { tasks, go } = useApp();
  const act = useAction();
  const [menu, setMenu] = useState<MenuPoint | null>(null);
  const open = tasks.filter((t) => t.subject_id === subject.id && t.status !== "done");
  const deadline = open.find((t) => t.due_date)?.due_date;
  const foot = open.length
    ? tasksCount(open.length) + (deadline ? tr(" · до {0}", short(deadline)) : "")
    : subject.event_count
      ? lessonsCount(subject.event_count)
      : tr("Без занять");
  const tile = (
    <button
      className={props.held ? "tile held" : "tile"}
      onPointerDown={props.onPress}
      data-color={subject.color}
      onClick={() => go({ screen: "subjects", subject: subject.id })}
      onContextMenu={(e) => setMenu(menuPoint(e))}
    >
      <span className="tile-top">
        <span className="ellipsis">
          {kindName(subject.kind).title}
          {recent && ` · ${ago(subject.updated_at)}`}
        </span>
        {subject.pinned && <Pin size={14} aria-label={tr("Закріплено")} />}
      </span>
      <h3>{subject.name}</h3>
      {!recent && <span className="small">{subject.teacher}</span>}
      {recent && subject.topics > 0 ? (
        <div className="tile-foot">
          <div className="tile-progress">
            <strong>{Math.round((subject.topics_done / subject.topics) * 100)}%</strong>
            <span>{tr("{0} / {1} тем", subject.topics_done, subject.topics)}</span>
          </div>
          <div className="progress">
            <span style={{ width: `${(subject.topics_done / subject.topics) * 100}%` }} />
          </div>
        </div>
      ) : (
        <div className="tile-foot">{foot}</div>
      )}
    </button>
  );
  return (
    <>
      {tile}
      {menu && (
        <ContextMenu at={menu} label={subject.name} onClose={() => setMenu(null)}>
          <button role="menuitem" onClick={() => act(() => api.pinSubject(subject.id, !subject.pinned))}>
            {subject.pinned ? tr("Відкріпити") : tr("Закріпити зверху")}
            {subject.pinned ? <PinOff size={15} /> : <Pin size={15} />}
          </button>
          {props.onEarlier && (
            <button role="menuitem" onClick={props.onEarlier}>
              {tr("Перемістити вперед")}
              <ArrowLeft size={15} />
            </button>
          )}
          {props.onLater && (
            <button role="menuitem" onClick={props.onLater}>
              {tr("Перемістити назад")}
              <ArrowRight size={15} />
            </button>
          )}
        </ContextMenu>
      )}
    </>
  );
}

export function Subjects() {
  const { subjects, go } = useApp();
  const [filter, setFilter] = useState<Filter>("all");
  const [creating, setCreating] = useState(false);
  const act = useAction();
  const shown = subjects.filter((s) => matches(s, filter));
  const pinned = (id: number) => subjects.find((s) => s.id === id)?.pinned;
  const save = (ids: number[]) => {
    // Під фільтром видно не всі плитки: решта лишається на своїх місцях.
    const next = [...ids];
    return act(() => api.orderSubjects(subjects.map((s) => (ids.includes(s.id) ? next.shift()! : s.id))));
  };
  const { list, order, held, press } = useTileOrder(
    shown.map((s) => s.id),
    pinned,
    save,
  );
  const swap = (id: number, by: number) => {
    const neighbour = order[order.indexOf(id) + by];
    if (neighbour === undefined || pinned(neighbour) !== pinned(id)) return undefined;
    return () => save(moved(order, id, neighbour));
  };

  return (
    <div className="page">
      <PageHeader title={tr("Предмети")} subtitle={subjectsCount(subjects.length)}>
        <button className="button primary" onClick={() => setCreating(true)}>
          {tr("+ Новий предмет")}
        </button>
      </PageHeader>
      {subjects.length === 0 ? (
        <Empty
          title={tr("Предметів ще немає")}
          text={tr("Імпортуй розклад у Календарі, і Lumenis сам створить плитки. Або додай предмет вручну.")}
        >
          <button className="button" onClick={() => go("calendar")}>
            {tr("До календаря")}
          </button>
        </Empty>
      ) : (
        <>
          <div className="toolbar">
            <Segmented value={filter} options={filters()} onChange={setFilter} />
          </div>
          {shown.length === 0 && <p className="muted">{tr("Предметів цього типу немає.")}</p>}
          <div className="tiles movable" ref={list}>
            {order.map((id) => {
              const subject = subjects.find((s) => s.id === id);
              return (
                subject && (
                  <SubjectTile
                    key={id}
                    subject={subject}
                    held={held === id}
                    onPress={press(id)}
                    onEarlier={swap(id, -1)}
                    onLater={swap(id, 1)}
                  />
                )
              );
            })}
          </div>
        </>
      )}
      {creating && <SubjectDialog onClose={() => setCreating(false)} />}
    </div>
  );
}
