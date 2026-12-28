import { ArrowUpRight } from "lucide-react";
import { api } from "../lib/api";
import { tr } from "../lib/i18n";
import { useAction, useApp } from "../lib/state";
import logo from "../ui/logo.svg";
import { Row } from "./Settings";
import { UpdateSettings } from "./Update";

const LICENSE = "https://www.gnu.org/licenses/gpl-3.0.html";
const SOURCE = "https://github.com/romanhrechin-prog/lumenis-source";

/** Вкладка «Про програму» в Налаштуваннях. */
export function About() {
  const { info } = useApp();
  const act = useAction();
  return (
    <>
      <div className="about">
        <img src={logo} alt="" draggable={false} />
        <h2>Lumenis</h2>
        <p className="secondary">{tr("Навчання, завдання й розклад в одному місці")}</p>
      </div>
      <div className="about-columns">
        <section>
          <h2>{tr("Оновлення")}</h2>
          {info.updates ? <UpdateSettings /> : <p className="muted small">Lumenis {info.version}</p>}
        </section>
        <section>
          <h2>{tr("Про Lumenis")}</h2>
          <ul className="rows">
            <Row title={tr("Автор")} text="© 2026 Lumenis Project">
              {null}
            </Row>
            <Row title={tr("Ліцензія")} text="GPL-3.0">
              <button className="button" onClick={() => act(() => api.openUrl(LICENSE))}>
                {tr("Прочитати")} <ArrowUpRight size={15} />
              </button>
            </Row>
            <Row title={tr("Відкритий код")} text={tr("{0} на GitHub", "lumenis-source")}>
              <button className="button" onClick={() => act(() => api.openUrl(SOURCE))}>
                {tr("Відкрити")} <ArrowUpRight size={15} />
              </button>
            </Row>
          </ul>
        </section>
      </div>
    </>
  );
}
