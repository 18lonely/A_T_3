import { useState } from "react";
import type { Repeat } from "../shared/bindings/Repeat";
import type { Schedule } from "../shared/bindings/Schedule";
import { dayClock, parseClock } from "../shared/format";
import { t } from "../shared/i18n";
import { StayAwakeIcon, StopIcon, WarningIcon } from "../shared/icons";
import { Field, Modal, ParsedInput } from "../shared/ui";

const REPEATS: Repeat[] = ["once", "hourly", "daily"];

export function ScheduleDialog(props: {
  current: Schedule | null;
  start: number;
  onClose: () => void;
  onSave: (schedule: Schedule | null) => void;
}) {
  const { current } = props;
  const [draft, setDraft] = useState<Schedule>(current ?? { repeat: "once", at: props.start });
  return (
    <Modal
      title={t("schedule-title")}
      onClose={props.onClose}
      footer={
        <>
          {current && (
            <button type="button" onClick={() => props.onSave(null)}>
              {t("schedule-cancel")}
            </button>
          )}
          <button type="button" onClick={props.onClose}>
            {t("action-cancel")}
          </button>
          <button
            type="button"
            className="primary"
            onClick={() => props.onSave({ repeat: draft.repeat, at: draft.at })}
          >
            {t("schedule-save")}
          </button>
        </>
      }
    >
      <div className="schedule">
      <fieldset className="choice">
        <legend>{t("schedule-repeat")}</legend>
        {REPEATS.map((repeat) => (
          <label key={repeat}>
            <input
              type="radio"
              name="repeat"
              checked={draft.repeat === repeat}
              onChange={() => setDraft({ ...draft, repeat })}
            />
            {t(`schedule-${repeat}`)}
          </label>
        ))}
      </fieldset>
      <Field label={t("schedule-at")} help={draft.repeat === "hourly" ? t("schedule-hourly-help") : undefined}>
        <ParsedInput
          value={draft.at}
          format={dayClock}
          parse={parseClock}
          placeholder="19:30:00"
          onChange={(at) => setDraft({ ...draft, at })}
        />
      </Field>
      <p className="muted">{t("schedule-help")}</p>
      </div>
    </Modal>
  );
}

/** Đóng cửa sổ khi đang phát là dừng cả show, nên phải hỏi. */
export function StopAndQuitDialog(props: { onClose: () => void; onStop: () => void }) {
  return (
    <Modal
      title={t("quit-playing-title")}
      onClose={props.onClose}
      footer={
        <>
          <button type="button" className="primary" onClick={props.onClose}>
            {t("quit-playing-stay")}
          </button>
          <button type="button" onClick={props.onStop}>
            <StopIcon aria-hidden />
            {t("quit-playing-stop")}
          </button>
        </>
      }
    >
      <p className="import-clean">
        <WarningIcon aria-hidden />
        {t("quit-playing-body")}
      </p>
    </Modal>
  );
}

/** Đang giữ máy không ngủ là đang trực show, nên không thoát ngay (BR-35). */
export function AwakeDialog(props: { onClose: () => void; onQuit: () => void }) {
  return (
    <Modal
      title={t("quit-awake-title")}
      onClose={props.onClose}
      footer={
        <>
          <button type="button" className="primary" onClick={props.onClose}>
            {t("quit-playing-stay")}
          </button>
          <button type="button" onClick={props.onQuit}>
            <StayAwakeIcon aria-hidden />
            {t("quit-awake-quit")}
          </button>
        </>
      }
    >
      <p>{t("quit-awake-body")}</p>
    </Modal>
  );
}
