import { Bluetooth, Copy, FolderOpen, Mail, Send, Share2, Smartphone } from "lucide-react";
import { useEffect, useState } from "react";
import { api, type FileRef, type ShareWay, type ShareWays } from "../lib/api";
import { useApp } from "../lib/state";
import { ContextMenu, type MenuPoint } from ".";
import { tr } from "../lib/i18n";

/** Пошук програм триває до секунди, тож робиться заздалегідь і один раз на запуск. */
let known: Promise<ShareWays> | undefined;
const findWays = () =>
  (known ??= api.shareWays().catch((e) => {
    known = undefined;
    throw e;
  }));

/** Меню «Поділитися». Показує лише те, що встановлено; отримувача вибирають уже в тій програмі. */
export function ShareButton(props: { files: FileRef[]; label: string; text?: string }) {
  const { files, label } = props;
  const { notify } = useApp();
  const [menu, setMenu] = useState<{ at: MenuPoint; ways: ShareWays } | null>(null);

  useEffect(() => void findWays().catch(() => {}), []);
  const open = async (button: HTMLElement) => {
    const { left, bottom } = button.getBoundingClientRect();
    try {
      setMenu({ at: { x: left, y: bottom + 6 }, ways: await findWays() });
    } catch (e) {
      notify(String(e));
    }
  };
  const share = (way: ShareWay, done?: string) => () =>
    api.shareFiles(files, way).then(
      () => done && notify(done),
      (e) => notify(String(e)),
    );
  const item = (way: ShareWay, text: string, Icon: typeof Copy, done?: string) => (
    <button role="menuitem" onClick={share(way, done)}>
      {text} <Icon size={15} />
    </button>
  );

  return (
    <>
      <button type="button" className={props.text ? "link share" : undefined} aria-label={label} title={props.text ? undefined : label} aria-haspopup="menu" onClick={(e) => open(e.currentTarget)}>
        <Share2 size={15} />
        {props.text}
      </button>
      {menu && (
        <ContextMenu at={menu.at} label={label} onClose={() => setMenu(null)}>
          {menu.ways.telegram && item("telegram", "Telegram", Send, tr("Вибери отримувача в Telegram."))}
          {/* KDE Connect приймає з команди лише один файл. */}
          {menu.ways.phone && files.length === 1 && item("phone", tr("На телефон (KDE Connect)"), Smartphone)}
          {menu.ways.bluetooth && item("bluetooth", "Bluetooth", Bluetooth)}
          {menu.ways.mail && item("mail", tr("Електронна пошта"), Mail)}
          {Object.values(menu.ways).some(Boolean) && <hr />}
          {item("copy", files.length > 1 ? tr("Копіювати файли") : tr("Копіювати файл"), Copy, tr("Скопійовано. Встав у будь-який чат: Ctrl+V."))}
          {item("folder", tr("Показати в папці"), FolderOpen)}
        </ContextMenu>
      )}
    </>
  );
}
