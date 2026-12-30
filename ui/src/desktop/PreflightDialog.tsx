import type { ReactNode } from "react";
import { t } from "../shared/i18n";
import { DoneIcon, UnknownIcon, WarningIcon } from "../shared/icons";
import type { Check, CheckId } from "../shared/preflight";
import { Modal } from "../shared/ui";

/** Danh sách kiểm trước giờ phát (S18). Kết quả đổi theo ngay khi sửa xong một mục. */
export function PreflightDialog(props: {
  checks: Check[];
  /** Nút sửa của từng mục, nếu sửa được ngay tại đây. */
  fixes: Partial<Record<CheckId, { label: string; run: () => void }>>;
  onSelect: (cue: string) => void;
  onClose: () => void;
}) {
  const left = props.checks.filter((check) => !check.ok).length;
  return (
    <Modal title={t("preflight-title")} onClose={props.onClose}>
      <p className={left > 0 ? "warn" : undefined} role="status">
        {left > 0 ? t("preflight-left", { count: left }) : t("preflight-ready")}
      </p>
      <ul className="preflight">
        {props.checks.map((check) => (
          <Row key={check.id} check={check} fix={props.fixes[check.id]} onSelect={props.onSelect} />
        ))}
      </ul>
      <div className="dialog-actions">
        <span className="muted">{t("preflight-note")}</span>
        <button type="button" className="primary" data-focus onClick={props.onClose}>
          {t("action-close")}
        </button>
      </div>
    </Modal>
  );
}

const ICONS: Record<string, ReactNode> = {
  true: <DoneIcon aria-hidden />,
  false: <WarningIcon aria-hidden />,
  null: <UnknownIcon aria-hidden />,
};

function Row({ check, fix, onSelect }: { check: Check; fix?: { label: string; run: () => void }; onSelect: (cue: string) => void }) {
  const { id, ok, cues } = check;
  return (
    <li data-check={id} data-ok={String(ok)}>
      {ICONS[String(ok)]}
      <div>
        <b>{t(ok === false ? `preflight-${id}-bad` : `preflight-${id}`, { count: cues.length })}</b>
        {ok === null && <small>{t("preflight-unknown")}</small>}
        {ok === false && <small>{t(`preflight-${id}-help`)}</small>}
        {ok === false && cues.length > 0 && (
          <div className="preflight-cues">
            {cues.map((cue) => (
              <button key={cue.id} type="button" title={cue.why || undefined} onClick={() => onSelect(cue.id)}>
                {cue.position}. {cue.name}
              </button>
            ))}
          </div>
        )}
      </div>
      {ok === false && fix && (
        <button type="button" onClick={fix.run}>
          {fix.label}
        </button>
      )}
    </li>
  );
}
