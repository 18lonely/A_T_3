import { useEffect, useState } from "react";
import type { PlanBackend } from "../shared/backend";
import type { BackgroundView } from "../shared/bindings/BackgroundView";
import { dayClock, length } from "../shared/format";
import { t } from "../shared/i18n";
import { WaitGoIcon, WarningIcon, WindowIcon } from "../shared/icons";
import { useCountdown } from "../shared/countdown";
import { RunningMark } from "../shared/RunningMark";

/** Ô trạng thái nằm trên cùng khi cửa sổ chính đang đóng, để luôn thấy app còn chạy (FR-30). */
export function Mini({ backend }: { backend: PlanBackend }) {
  const [view, setView] = useState<BackgroundView | null>(null);
  useEffect(() => backend.watchBackground(setView), [backend]);
  if (!view) return null;
  return <Status backend={backend} view={view} />;
}

function Status({ backend, view }: { backend: PlanBackend; view: BackgroundView }) {
  const { playback } = view;
  const { state, schedule, sending } = playback;
  const waiting = state === "idle" && schedule !== null;
  const ticking = state === "running" || state === "looping";
  const left = useCountdown(waiting ? schedule.remainingMs : playback.remainingMs, ticking || waiting, view);
  const title = t(`background-title-${waiting ? "waiting" : state}`);
  return (
    <main className="mini" data-state={state} aria-label={t("background-mini")} data-tauri-drag-region>
      <img className="mini-logo" src="/logo.svg" alt="RecMedia" data-tauri-drag-region />
      <span className="mini-time" role="timer" data-tauri-drag-region>
        {state === "holding" ? <WaitGoIcon aria-hidden /> : left !== null && (ticking || waiting || state === "paused") ? length(left) : "–"}
      </span>
      <span className="mini-text" data-tauri-drag-region>
        <b data-tauri-drag-region>
          {ticking && <RunningMark label={t("cue-running")} />}
          {title}
          {sending !== "on" && state !== "idle" && (
            <WarningIcon role="img" aria-label={t(`sending-${sending}`)} aria-hidden={false} />
          )}
        </b>
        <small data-tauri-drag-region>
          {view.position > 0
            ? t("background-cue", { position: view.position, total: view.total, name: view.cue })
            : waiting
              ? t("background-alarm", { time: dayClock(schedule.at) })
              : t("background-idle-help")}
        </small>
      </span>
      <button type="button" className="primary" onClick={() => void backend.openMain()}>
        <WindowIcon aria-hidden />
        {t("background-open")}
      </button>
    </main>
  );
}
