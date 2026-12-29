import { useState } from "react";
import type { Cue } from "../shared/bindings/Cue";
import type { ShowOverlay } from "../shared/bindings/ShowOverlay";
import { itemLabel, waitsForInput } from "../shared/commands";
import { clock } from "../shared/format";
import { t } from "../shared/i18n";
import { DoneIcon, RefreshIcon, WarningIcon } from "../shared/icons";
import { cueOverlayLabel, overlayWarning } from "../shared/overlays";
import { Modal } from "../shared/ui";

export interface WaitingCue {
  cue: Cue;
  position: number;
  /** Tên các lệnh và overlay đang thiếu input. */
  missing: string[];
}

export const waitingCues = (cues: Cue[], show: ShowOverlay[], known: ReadonlySet<string> | null): WaitingCue[] =>
  cues
    .map((cue, index) => ({
      cue,
      position: index + 1,
      missing: [
        ...cue.items.filter((item) => waitsForInput(item, known)).map(itemLabel),
        ...cue.overlays
          .filter((overlay) => overlayWarning(overlay, show, known) === "missing")
          .map((overlay) => cueOverlayLabel(overlay, show)),
      ],
    }))
    .filter(({ missing }) => missing.length > 0);

/** Các cue có lệnh trỏ tới input mà vMix đang nối không có. */
export function WaitingDialog(props: {
  waiting: WaitingCue[];
  /** `null` ở Mock Mode, vì không có vMix để đọc lại. */
  onRescan: (() => void) | null;
  onSelect: (id: string) => void;
  onClose: () => void;
}) {
  const { waiting } = props;
  const [rescanned, setRescanned] = useState<number | null>(null);
  return (
    <Modal title={t("waiting-title")} onClose={props.onClose}>
      {waiting.length === 0 ? (
        <p className="import-clean">
          <DoneIcon aria-hidden />
          {t("waiting-none")}
        </p>
      ) : (
        <>
          <p>{t(props.onRescan ? "waiting-body" : "waiting-body-mock")}</p>
          <ul className="waiting-cues">
            {waiting.map(({ cue, position, missing }) => (
              <li key={cue.id}>
                <button type="button" onClick={() => props.onSelect(cue.id)}>
                  <WarningIcon aria-hidden />
                  <span>
                    <b>
                      {position}. {cue.name}
                    </b>
                    <small>{missing.join(", ")}</small>
                  </span>
                </button>
              </li>
            ))}
          </ul>
        </>
      )}
      <div className="dialog-actions">
        {rescanned && <span className="muted">{t("waiting-rescanned", { time: clock(rescanned) })}</span>}
        <button type="button" onClick={props.onClose}>
          {t("action-close")}
        </button>
        {props.onRescan && waiting.length > 0 && (
          <button type="button" className="primary" onClick={() => {
              props.onRescan?.();
              setRescanned(Date.now());
            }}
          >
            <RefreshIcon aria-hidden />
            {t("waiting-rescan")}
          </button>
        )}
      </div>
    </Modal>
  );
}
