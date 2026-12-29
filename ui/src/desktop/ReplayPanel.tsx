import { useState } from "react";
import type { ReplaySetup } from "../shared/bindings/ReplaySetup";
import type { VmixState } from "../shared/bindings/VmixState";
import { t } from "../shared/i18n";
import { EditIcon } from "../shared/icons";
import { cameraNumbers, hasDesk, MAX_CAMERAS, REPLAY_TIMES, TIME_SETS, type SendReplay } from "../shared/replay";
import { QuickReplay, ReplayDesk, ReplayRecord } from "../shared/ReplayDesk";
import { Field, IconButton, Modal } from "../shared/ui";

interface Props {
  vmix: VmixState;
  setup: ReplaySetup;
  blocked: string | null;
  selected: number;
  onSelect: (camera: number) => void;
  send: SendReplay;
  /** `null` khi chưa mở kế hoạch: tên camera lưu cùng kế hoạch. */
  onChange: ((setup: ReplaySetup) => void) | null;
}

/** Bảng Replay (S10): replay nhanh, và bàn replay khi nối vMix 30. */
export function ReplayPanel({ vmix, setup, blocked, selected, onSelect, send, onChange }: Props) {
  const [editing, setEditing] = useState(false);
  const { replay } = vmix;
  const note = blocked ?? (replay ? null : t("replay-none"));
  const disabled = note !== null;
  return (
    <div className="mixer replay">
      <div className="toolbar">
        <h2>{t("replay-title")}</h2>
        <IconButton
          label={t(onChange ? "replay-setup" : "replay-setup-needs-plan")}
          disabled={!onChange}
          onClick={() => setEditing(true)}
        >
          <EditIcon aria-hidden />
        </IconButton>
        <ReplayRecord recording={replay?.recording ?? false} disabled={disabled} send={send} />
      </div>
      {note && <p className="warn panel-note">{note}</p>}
      <div className="panel-scroll">
        <QuickReplay
          setup={setup}
          recording={replay?.recording ?? false}
          disabled={disabled}
          selected={Math.min(selected, setup.cameras)}
          onSelect={onSelect}
          send={send}
        />
        {replay && hasDesk(vmix) ? (
          <>
            <h3>{t("replay-desk")}</h3>
            <ReplayDesk replay={replay} setup={setup} disabled={disabled} send={send} />
          </>
        ) : (
          replay && <p className="muted panel-hint">{t("replay-needs-30", { version: vmix.version })}</p>
        )}
      </div>
      {editing && onChange && (
        <SetupDialog
          setup={setup}
          onClose={() => setEditing(false)}
          onSave={(next) => {
            onChange(next);
            setEditing(false);
          }}
        />
      )}
    </div>
  );
}

function SetupDialog(props: { setup: ReplaySetup; onSave: (setup: ReplaySetup) => void; onClose: () => void }) {
  const [draft, setDraft] = useState(props.setup);
  return (
    <Modal title={t("replay-setup")} onClose={props.onClose}>
      <form
        className="replay-setup"
        onSubmit={(event) => {
          event.preventDefault();
          props.onSave(draft);
        }}
      >
        <Field label={t("replay-times")}>
          <select value={draft.times} onChange={(event) => setDraft({ ...draft, times: event.target.value as ReplaySetup["times"] })}>
            {TIME_SETS.map((set) => (
              <option key={set} value={set}>
                {t(`replay-times-${set}`)} ({REPLAY_TIMES[set].join(", ")} {t("replay-unit")})
              </option>
            ))}
          </select>
        </Field>
        <Field label={t("replay-cameras")} help={t("replay-cameras-help")}>
          <select value={draft.cameras} onChange={(event) => setDraft({ ...draft, cameras: Number(event.target.value) })}>
            {Array.from({ length: MAX_CAMERAS }, (_, index) => (
              <option key={index} value={index + 1}>
                {index + 1}
              </option>
            ))}
          </select>
        </Field>
        <fieldset>
          <legend>{t("replay-names")}</legend>
          {cameraNumbers(draft).map((camera) => (
            <Field key={camera} label={t("replay-camera", { number: camera })}>
              <input
                maxLength={50}
                value={draft.names[String(camera)] ?? ""}
                onChange={(event) => setDraft({ ...draft, names: { ...draft.names, [camera]: event.target.value } })}
              />
            </Field>
          ))}
        </fieldset>
        <div className="dialog-actions">
          <button type="button" onClick={props.onClose}>
            {t("action-cancel")}
          </button>
          <button className="primary">{t("action-save")}</button>
        </div>
      </form>
    </Modal>
  );
}
