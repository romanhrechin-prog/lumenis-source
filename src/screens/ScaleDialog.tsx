import { useState } from "react";
import { api } from "../lib/api";
import { mark, MARKS } from "../lib/labels";
import { useApp } from "../lib/state";
import { Field, FormDialog } from "../ui";
import { tr } from "../lib/i18n";

/** Від скількох відсотків ставиться кожна оцінка. */
export function ScaleDialog({ onClose }: { onClose: () => void }) {
  const { study, refresh } = useApp();
  const [limits, setLimits] = useState(study.scale.map(mark));
  return (
    <FormDialog
      title={tr("Оцінки у відсотках")}
      subtitle={tr("Від скількох відсотків ставиться кожна оцінка")}
      onClose={onClose}
      onSave={async () => {
        const scale = limits.map((l) => (l.trim() ? Number(l.trim().replace(",", ".")) : NaN));
        if (scale.some(Number.isNaN)) throw tr("Заповни всі поля числами.");
        await api.saveStudy({ ...study, scale });
        await refresh();
      }}
    >
      <div className="columns">
        {MARKS.map((m, i) => (
          <Field key={m} label={tr("{0} — від, %", mark(m))}>
            <input
              className="input"
              inputMode="decimal"
              value={limits[i]}
              onChange={(e) => setLimits(limits.map((l, x) => (x === i ? e.target.value : l)))}
            />
          </Field>
        ))}
      </div>
      <p className="muted small">
        {tr("Менше за першу межу — це 2. Середні бали з відсотковими оцінками перерахуються одразу.")}
      </p>
    </FormDialog>
  );
}
