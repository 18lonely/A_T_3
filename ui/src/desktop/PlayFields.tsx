import type { PlanDefaults } from "../shared/bindings/PlanDefaults";
import { BUSES, effects, functionLabel } from "../shared/commands";
import { t } from "../shared/i18n";
import { Field } from "../shared/ui";

/** Cách phát của một kế hoạch. Dùng trong Thông tin và trong Cài đặt cho kế hoạch tạo mới. */
export function PlayFields(props: { value: PlanDefaults; onChange: (change: Partial<PlanDefaults>) => void }) {
  const { value, onChange } = props;
  return (
    <>
      <Field label={t("info-dragEffect")}>
        <select value={value.dragEffect} onChange={(e) => onChange({ dragEffect: e.target.value })}>
          {effects().map((name) => (
            <option key={name} value={name}>
              {functionLabel(name)}
            </option>
          ))}
        </select>
      </Field>
      <Field label={t("info-stillSeconds")}>
        <input
          type="number"
          min={1}
          max={3600}
          value={value.stillSeconds}
          onChange={(e) => e.target.valueAsNumber >= 1 && onChange({ stillSeconds: Math.round(e.target.valueAsNumber) })}
        />
      </Field>
      <div className="field span-2">
        <label className="check">
          <input
            type="checkbox"
            checked={value.fade.on}
            onChange={(e) => onChange({ fade: { ...value.fade, on: e.target.checked } })}
          />
          {t("info-fade")}
        </label>
        <small>{t("info-fade-help")}</small>
      </div>
      <Field label={t("info-fade-ms")}>
        <input
          type="number"
          min={0}
          max={10_000}
          step={100}
          disabled={!value.fade.on}
          value={value.fade.ms}
          onChange={(e) => e.target.valueAsNumber >= 0 && onChange({ fade: { ...value.fade, ms: Math.round(e.target.valueAsNumber) } })}
        />
      </Field>
      <Field label={t("info-fade-level")}>
        <input
          type="number"
          min={0}
          max={100}
          disabled={!value.fade.on}
          value={value.fade.level}
          onChange={(e) =>
            e.target.valueAsNumber >= 0 &&
            e.target.valueAsNumber <= 100 &&
            onChange({ fade: { ...value.fade, level: Math.round(e.target.valueAsNumber) } })
          }
        />
      </Field>
      <div className="field span-2" role="group" aria-label={t("info-buses")}>
        <span>{t("info-buses")}</span>
        <div className="buses">
          {BUSES.map((bus) => (
            <label className="check" key={bus}>
              <input
                type="checkbox"
                checked={value.buses.includes(bus)}
                onChange={(e) => onChange({ buses: BUSES.filter((b) => (b === bus ? e.target.checked : value.buses.includes(b))) })}
              />
              {bus}
            </label>
          ))}
        </div>
        <small>{t("info-buses-help")}</small>
      </div>
      <div className="field span-2">
        <label className="check">
          <input type="checkbox" checked={value.rewind} onChange={(e) => onChange({ rewind: e.target.checked })} />
          {t("info-rewind")}
        </label>
        <small>{t("info-rewind-help")}</small>
      </div>
    </>
  );
}
