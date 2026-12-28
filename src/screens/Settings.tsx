import { open } from "@tauri-apps/plugin-dialog";
import { type ReactNode, useState } from "react";
import { api, type Semester } from "../lib/api";
import { full } from "../lib/dates";
import { mark, MARKS, REMIND_HOURS, remindLabel } from "../lib/labels";
import { savePages } from "../lib/page";
import { changeLanguage } from "../lib/language";
import { saveSettings, settings, type SettingsTab } from "../lib/settings";
import { useAction, useApp } from "../lib/state";
import { Dialog, PageHeader, Segmented } from "../ui";
import { About } from "./About";
import { useExport, useRestore } from "./Backup";
import { DriveSettings } from "./Drive";
import { MoodleSettings } from "./Moodle";
import { ScaleDialog } from "./ScaleDialog";
import { SemesterDialog } from "./SemesterDialog";
import { TemplateDialog } from "./TopicDialogs";
import { LANGUAGES, plural, tr } from "../lib/i18n";

export function Row(props: { title: string; text: ReactNode; children: ReactNode }) {
  return (
    <li>
      <div>
        <span className="grow">
          <div>{props.title}</div>
          <div className="muted small selectable">{props.text}</div>
        </span>
        {props.children}
      </div>
    </li>
  );
}

const FOCUS_MINUTES = [15, 20, 25, 30, 40, 45, 50, 60, 75, 90, 120];
const BREAK_MINUTES = [5, 10, 15, 20, 30];
const GOALS = [1, 2, 3, 4, 5, 6, 7, 8];

function NumberSelect(props: {
  label: string;
  value: number;
  options: number[];
  text: (value: number) => string;
  onChange: (value: number) => void;
}) {
  return (
    <select
      className="input short"
      aria-label={props.label}
      value={props.value}
      onChange={(e) => props.onChange(Number(e.target.value))}
    >
      {props.options.map((n) => (
        <option key={n} value={n}>
          {props.text(n)}
        </option>
      ))}
    </select>
  );
}

function semesterNote(s: Semester): string {
  // Спеціалізація записана як «назва|група», група буває порожня.
  const chosen = Object.entries(s.import_profile?.subgroups ?? {});
  if (s.import_profile) chosen.unshift(s.import_profile.specialization.split("|") as [string, string]);
  const profile = chosen
    .filter(([name]) => name)
    .map(([name, group]) => name[0].toUpperCase() + name.slice(1) + (group ? ` gr.${group}` : ""))
    .join(", ");
  return [
    `${full(s.start_date)} – ${full(s.end_date)}`,
    s.program,
    s.last_import && tr("розклад від {0}", full(s.last_import)),
    profile && tr("мій розклад: {0}", profile),
  ]
    .filter(Boolean)
    .join(" · ");
}

export function SettingsScreen({ section }: { section?: SettingsTab }) {
  const { remember, info, semesters, study, background, refresh, changeSettings, notify } = useApp();
  const act = useAction();
  const [editing, setEditing] = useState<Semester | "new" | null>(null);
  const [scaling, setScaling] = useState(false);
  const [templating, setTemplating] = useState(false);
  const [target, setTarget] = useState<string | null>(null);
  const backup = useExport(notify);
  const restore = useRestore(notify);
  const tab = section ?? settings.tab;

  const chooseFolder = async () => {
    try {
      setTarget(await open({ directory: true, title: tr("Нова папка даних") }));
    } catch (e) {
      notify(String(e));
    }
  };

  return (
    <div className="page settings">
      <PageHeader title={tr("Налаштування")} />
      <div className="settings-tabs">
        <Segmented
          value={tab}
          options={[
            ["general", tr("Загальні")],
            ["study", tr("Навчання")],
            ["reminders", tr("Нагадування")],
            ["sync", tr("Синхронізація")],
            ["data", tr("Дані")],
            ["about", tr("Про програму")],
          ]}
          onChange={(next) => {
            saveSettings({ tab: next });
            remember({ screen: "settings", section: next });
          }}
        />
      </div>
      {tab === "general" && (
        <section className="wide">
          <ul className="rows">
            <Row title={tr("Мова")} text={tr("Файли й папки на диску зберігають свої назви")}>
              <Segmented
                value={settings.language}
                options={LANGUAGES}
                onChange={(language) => changeLanguage(language, "settings").catch((e) => notify(String(e)))}
              />
            </Row>
            {settings.language !== "pl" && (
              <Row title={tr("Назви типів занять")} text={tr("Лекції, лабораторні, вправи та інші")}>
                <Segmented
                  value={settings.kinds}
                  options={[
                    ["polish", tr("Польською")],
                    ["interface", tr("Мовою програми")],
                  ]}
                  onChange={(kinds) => changeSettings({ kinds })}
                />
              </Row>
            )}
            <Row title={tr("Кольорова тема")} text={tr("Діє одразу на весь застосунок")}>
              <Segmented
                value={settings.theme}
                options={[
                  ["dark", tr("Чорна")],
                  ["gray", tr("Темно-сіра")],
                  ["light", tr("Біла")],
                ]}
                onChange={(theme) => changeSettings({ theme })}
              />
            </Row>
            <Row title={tr("Перший день тижня")} text={tr("У календарі та в тижневому огляді")}>
              <Segmented
                value={settings.firstDay ? "monday" : "sunday"}
                options={[
                  ["monday", tr("Понеділок")],
                  ["sunday", tr("Неділя")],
                ]}
                onChange={(day) => changeSettings({ firstDay: day === "monday" ? 1 : 0 })}
              />
            </Row>
          </ul>
        </section>
      )}
      {tab === "study" && (
        <>
          <section>
            <div className="section-title">
              <h2>{tr("Семестри")}</h2>
              <button className="link" onClick={() => setEditing("new")}>
                {tr("+ Новий семестр")}
              </button>
            </div>
            <ul className="rows">
              {semesters.map((s) => (
                <Row key={s.id} title={s.name} text={semesterNote(s)}>
                  <button className="button" onClick={() => setEditing(s)}>
                    {tr("Змінити")}
                  </button>
                </Row>
              ))}
            </ul>
          </section>
          <section>
            <h2>{tr("Теми й оцінки")}</h2>
            <ul className="rows">
              <Row title={tr("Шаблон теми")} text={tr("Розділи, з яких починається сторінка кожної нової теми")}>
                <button className="button" onClick={() => setTemplating(true)}>
                  {tr("Змінити")}
                </button>
              </Row>
              <Row
                title={tr("Оцінки у відсотках")}
                text={tr("Переведення у шкалу 2–5: {0}", MARKS.map((m, i) => tr("від {0} % — {1}", mark(study.scale[i]), mark(m))).join(" · "))}
              >
                <button className="button" onClick={() => setScaling(true)}>
                  {tr("Змінити")}
                </button>
              </Row>
            </ul>
          </section>
          <section>
            <h2>{tr("Фокус")}</h2>
            <ul className="rows">
              <Row title={tr("Таймер фокусу")} text={tr("Скільки триває сесія й перерва після неї та скільки сесій хочеш робити за день")}>
                <NumberSelect
                  label={tr("Тривалість фокусу")}
                  value={study.focus_minutes}
                  options={FOCUS_MINUTES}
                  text={(n) => tr("{0} хв", n)}
                  onChange={(focus_minutes) => act(() => api.saveStudy({ ...study, focus_minutes }))}
                />
                <NumberSelect
                  label={tr("Тривалість перерви")}
                  value={study.break_minutes}
                  options={BREAK_MINUTES}
                  text={(n) => tr("перерва {0} хв", n)}
                  onChange={(break_minutes) => act(() => api.saveStudy({ ...study, break_minutes }))}
                />
                <NumberSelect
                  label={tr("Сесій на день")}
                  value={study.focus_goal}
                  options={GOALS}
                  text={(n) => plural(n, "сесія", "сесії", "сесій")}
                  onChange={(focus_goal) => act(() => api.saveStudy({ ...study, focus_goal }))}
                />
              </Row>
            </ul>
          </section>
        </>
      )}
      {tab === "reminders" && (
        <section>
          <ul className="rows">
            <Row
              title={tr("Коли нагадувати про дедлайн")}
              text={tr("Якщо в завданні не вказано інше. Для терміну без часу години відлічуються від 18:00")}
            >
              <select
                className="input short"
                aria-label={tr("Коли нагадувати про дедлайн")}
                value={study.remind_hours}
                onChange={(e) => act(() => api.saveStudy({ ...study, remind_hours: Number(e.target.value) }))}
              >
                {[0, ...REMIND_HOURS].map((h) => (
                  <option key={h} value={h}>
                    {remindLabel(h)}
                  </option>
                ))}
              </select>
            </Row>
            <Row
              title={tr("Нагадувати, коли Lumenis закрито")}
              text={tr("Невелика частина Lumenis без вікна запускатиметься разом із комп'ютером і надсилатиме сповіщення")}
            >
              <Segmented
                value={background ? "on" : "off"}
                options={[
                  ["on", tr("Так")],
                  ["off", tr("Ні")],
                ]}
                onChange={(value) => act(() => api.setBackground(value === "on"))}
              />
            </Row>
          </ul>
        </section>
      )}
      {tab === "sync" && (
        <>
          <MoodleSettings />
          <DriveSettings />
        </>
      )}
      {tab === "data" && (
        <section>
          <ul className="rows">
            <Row title={tr("Папка даних")} text={info.data_dir}>
              <button className="button" onClick={() => act(api.openDataFolder)}>
                {tr("Відкрити")}
              </button>
              {!info.data_dir_fixed && (
                <button className="button" onClick={chooseFolder}>
                  {tr("Змінити")}
                </button>
              )}
            </Row>
            <Row
              title={tr("Резервна копія")}
              text={backup.saved ? tr("Збережено: {0}", backup.saved) : tr("Усі дані в одному файлі .zip. Тримай його на іншому диску або у хмарі")}
            >
              <button className="button" disabled={backup.busy} onClick={backup.start}>
                {backup.busy ? tr("Зберігаю…") : tr("Зберегти копію")}
              </button>
            </Row>
            <Row title={tr("Відновити з копії")} text={tr("Повертає дані з файлу резервної копії, зокрема на новому комп'ютері")}>
              <button className="button" disabled={backup.busy} onClick={restore.choose}>
                {tr("Вибрати файл")}
              </button>
            </Row>
          </ul>
          <p className="muted small note-below">
            {tr("У папці даних лежать база lumenis.db, теми й нотатки у файлах .md та папка «Видалене», куди потрапляють видалені файли.")}
          </p>
        </section>
      )}
      {tab === "about" && <About />}

      {editing && (
        <SemesterDialog
          semester={editing === "new" ? undefined : editing}
          onSaved={refresh}
          onClose={() => setEditing(null)}
        />
      )}
      {scaling && <ScaleDialog onClose={() => setScaling(false)} />}
      {templating && <TemplateDialog onClose={() => setTemplating(false)} />}
      {restore.dialog}
      {target && <MoveDialog target={target} onClose={() => setTarget(null)} />}
    </div>
  );
}

function MoveDialog({ target, onClose }: { target: string; onClose: () => void }) {
  const { info } = useApp();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const move = async () => {
    setBusy(true);
    setError("");
    try {
      await savePages();
      // Якщо все вдалося, застосунок перезапускається і сюди вже не повертається.
      await api.moveData(target);
    } catch (e) {
      setError(String(e));
      setBusy(false);
    }
  };
  return (
    <Dialog
      title={tr("Змінити папку даних?")}
      onClose={() => !busy && onClose()}
      footer={
        <>
          <button className="button" disabled={busy} onClick={onClose}>
            {tr("Скасувати")}
          </button>
          <button className="button primary" disabled={busy} onClick={move}>
            {busy ? tr("Копіюю…") : tr("Змінити й перезапустити")}
          </button>
        </>
      }
    >
      <p className="selectable">{target}</p>
      <p className="secondary">
        {tr("У порожню папку Lumenis скопіює всі дані. Якщо там уже є дані Lumenis, він відкриє їх. Стара папка {0} залишиться без змін, видалити її можна вручну.", info.data_dir)}
      </p>
      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
    </Dialog>
  );
}
