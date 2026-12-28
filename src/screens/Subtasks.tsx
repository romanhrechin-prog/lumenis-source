import { X } from "lucide-react";
import { useState } from "react";
import type { Subtask } from "../lib/api";
import { tr } from "../lib/i18n";

/** Чекліст у вікні завдання. Зберігається разом із завданням. */
export function Subtasks(props: { items: Subtask[]; onChange: (items: Subtask[]) => void }) {
  const { items, onChange } = props;
  const [title, setTitle] = useState("");
  const change = (index: number, part: Partial<Subtask>) =>
    onChange(items.map((item, i) => (i === index ? { ...item, ...part } : item)));
  const add = () => {
    if (!title.trim()) return;
    onChange([...items, { id: null, title: title.trim(), done: false }]);
    setTitle("");
  };
  return (
    <div className="field">
      <span>{tr("Підзадачі")}</span>
      {items.length > 0 && (
        <ul className="subtasks editable">
          {items.map((item, i) => (
            <li key={i} className={item.done ? "done" : undefined}>
              <input
                type="checkbox"
                aria-label={tr("Виконано: {0}", item.title)}
                checked={item.done}
                onChange={(e) => change(i, { done: e.target.checked })}
              />
              <input
                className="input"
                aria-label={tr("Назва підзадачі")}
                value={item.title}
                onChange={(e) => change(i, { title: e.target.value })}
                onKeyDown={(e) => e.key === "Enter" && e.preventDefault()}
              />
              <button
                type="button"
                className="link"
                aria-label={tr("Прибрати {0}", item.title)}
                onClick={() => onChange(items.filter((_, x) => x !== i))}
              >
                <X size={15} />
              </button>
            </li>
          ))}
        </ul>
      )}
      <input
        className="input"
        aria-label={tr("Нова підзадача")}
        placeholder={tr("+ Підзадача, Enter додає")}
        value={title}
        onChange={(e) => setTitle(e.target.value)}
        // Дописане, але не підтверджене Enter, теж має зберегтися.
        onBlur={add}
        onKeyDown={(e) => {
          if (e.key !== "Enter") return;
          e.preventDefault();
          add();
        }}
      />
    </div>
  );
}
