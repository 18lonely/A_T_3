import { Fragment } from "react";
import { t } from "../shared/i18n";
import { ShortcutsIcon } from "../shared/icons";
import { VMIX_KEYS } from "../shared/vmixKeys";
import { Panel } from "../shared/ui";

const APP_KEYS = [
  { id: "app-play", keys: ["P"] },
  { id: "app-go", keys: ["G"] },
  { id: "app-wait", keys: ["W"] },
] as const;

function Keys({ rows }: { rows: readonly { id: string; keys: readonly string[] }[] }) {
  return (
    <dl>
      {rows.map(({ id, keys }) => (
        <Fragment key={id}>
          <dt>{keys.map((key) => (key === "…" ? <span key={key}>–</span> : <kbd key={key}>{key}</kbd>))}</dt>
          <dd>{t(`keys-${id}`)}</dd>
        </Fragment>
      ))}
    </dl>
  );
}

/** Bật tắt phím tắt vMix và bảng tham chiếu (F-27, FR-57). */
export function ShortcutsPanel({ on, onChange }: { on: boolean; onChange: (on: boolean) => void }) {
  return (
    <Panel
      iconOnly
      className="shortcuts-panel"
      label={t("keys-title")}
      hint={t(on ? "keys-on" : "keys-off")}
      trigger={<ShortcutsIcon aria-hidden />}
    >
      <ShortcutsTable on={on} onChange={onChange} />
    </Panel>
  );
}

export function ShortcutsTable({ on, onChange }: { on: boolean; onChange: (on: boolean) => void }) {
  return (
    <div className="shortcuts">
      <header>
        <h3>{t("keys-vmix")}</h3>
        <label className="check">
          <input type="checkbox" checked={on} onChange={(event) => onChange(event.target.checked)} />
          {t("keys-enable")}
        </label>
      </header>
      <div data-off={!on}>
        <Keys rows={VMIX_KEYS} />
      </div>
      <p>{t("keys-help")}</p>
      <h3>{t("keys-app")}</h3>
      <Keys rows={APP_KEYS} />
    </div>
  );
}
