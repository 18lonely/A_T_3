import { useLayoutEffect, useRef, type ReactNode } from "react";
import type { PlanBackend } from "../shared/backend";
import type { Plan } from "../shared/bindings/Plan";
import type { PlaybackView } from "../shared/bindings/PlaybackView";
import { goesEarly, isPlaying, useCountdown, waitsForGo } from "../shared/countdown";
import { dayClock, length } from "../shared/format";
import { t } from "../shared/i18n";
import {
  ClearIcon,
  GoIcon,
  LoopIcon,
  PauseIcon,
  PinIcon,
  PlayIcon,
  ScheduleIcon,
  StopIcon,
  WaitGoIcon,
  WarningIcon,
} from "../shared/icons";
import { IconButton } from "../shared/ui";

interface Props {
  backend: PlanBackend;
  plan: Plan;
  view: PlaybackView;
  /** Cue đang chọn, là nơi bắt đầu khi bấm Phát. */
  selected: string | null;
  /** Đã nối vMix hoặc đang ở Mock Mode. */
  ready: boolean;
  onPlay: () => void;
  onGo: () => void;
  onWait: () => void;
  onSchedule: () => void;
  /** Mở hộp thoại cho phép gửi lệnh tới vMix thật đang nối. */
  onAllow: () => void;
  /** Nút CAT và OVL. */
  children: ReactNode;
}

export function PlaybackBar(props: Props) {
  const { backend, plan, view, selected, ready, onPlay, onGo, onWait, onSchedule, onAllow } = props;
  const { state } = view;
  const playing = isPlaying(view);
  const waiting = waitsForGo(view);
  const index = plan.cues.findIndex((cue) => cue.id === view.cue);
  const cue = plan.cues[index];
  const early = goesEarly(view, cue?.after);
  const next = plan.cues[index + 1] ?? (view.repeat ? plan.cues[0] : undefined);
  const from = plan.cues.findIndex((c) => c.id === selected);
  const seconds = useCountdown(view.remainingMs, state === "running" || state === "looping", view);
  const active = state === "running" || state === "looping";
  const canStart = ready && plan.cues.length > 0;
  const blocked = canStart ? undefined : t(plan.cues.length === 0 ? "play-no-cue" : "play-not-connected");

  return (
    <section className="playback" data-state={state} aria-label={t("play-label")}>
      <div className="transport">
        {active ? (
          <button type="button" className="play" title={t("play-pause-help")} onClick={() => void backend.pause()}>
            <PauseIcon className="swap" aria-hidden />
            {t("play-pause")}
            <kbd>P</kbd>
          </button>
        ) : (
          <button
            type="button"
            className="play"
            disabled={!canStart || state === "holding"}
            title={blocked ?? (state === "idle" ? t("play-from", { number: Math.max(from, 0) + 1 }) : undefined)}
            onClick={onPlay}
          >
            <PlayIcon className="swap" aria-hidden />
            {t(state === "paused" ? "play-resume" : "play-start")}
            <kbd>P</kbd>
          </button>
        )}
        <button
          type="button"
          className="go"
          data-ready={waiting}
          disabled={!canStart || (playing && !waiting && !early)}
          title={blocked ?? t(waiting ? "play-go-help" : early ? "play-go-early" : playing ? "play-go-running" : "play-go-idle")}
          onClick={onGo}
        >
          <GoIcon aria-hidden />
          GO
          <kbd>G</kbd>
        </button>
        <button type="button" disabled={!playing} title={t("play-stop-help")} onClick={() => void backend.stop()}>
          <StopIcon aria-hidden />
          {t("play-stop")}
        </button>
        <button
          type="button"
          disabled={!cue}
          aria-pressed={cue !== undefined && cue.after !== "continue"}
          title={t("play-wait-help")}
          onClick={onWait}
        >
          <WaitGoIcon aria-hidden />
          {t("play-wait")}
          <kbd>W</kbd>
        </button>
        <button
          type="button"
          aria-pressed={view.repeat}
          title={t("play-repeat-help")}
          onClick={() => void backend.setRepeat(!view.repeat)}
        >
          <LoopIcon aria-hidden />
          {t("play-repeat")}
        </button>
      </div>

      <div className="now">
        {cue ? (
          <>
            <span className="now-time" role="timer">
              {waiting && state === "holding" ? (
                <b className="hold">{t("play-hold")}</b>
              ) : (
                length(seconds ?? 0)
              )}
            </span>
            <span className="now-cue">
              <b>
                {index + 1}/{plan.cues.length} · {cue.name}
              </b>
              <small>
                {state === "looping" && <em>{t("play-looping")}</em>}
                {state === "paused" && <em>{t("play-paused")}</em>}
                {view.silent ? (
                  <em>{t("play-silent")}</em>
                ) : (
                  view.commands > 0 && <span>{t("play-commands", { done: view.done, total: view.commands })}</span>
                )}
                <span>{next ? t("play-next", { name: next.name }) : t("play-last")}</span>
              </small>
            </span>
          </>
        ) : (
          <span className="now-cue muted">{blocked ?? t("play-idle", { number: Math.max(from, 0) + 1 })}</span>
        )}
      </div>

      {view.sending !== "on" && (playing || view.sending !== "offline") && (
        view.sending === "locked" && !playing ? (
          <button type="button" className="not-sending" title={`${t("sending-locked-help")} ${t("sending-locked-press")}`} onClick={onAllow}>
            <PinIcon aria-hidden />
            {t("sending-locked")}
          </button>
        ) : (
          <span className="not-sending" title={t(`sending-${view.sending}-help`)}>
            <WarningIcon aria-hidden />
            {t(`sending-${view.sending}`)}
          </span>
        )
      )}

      <div className="vmix-tools">{props.children}</div>

      <div className="alarm">
        <button type="button" title={t("schedule-title")} aria-pressed={view.schedule !== null} onClick={onSchedule}>
          <ScheduleIcon aria-hidden />
          {view.schedule ? <AlarmTime view={view} /> : t("schedule-open")}
        </button>
        {view.schedule && (
          <IconButton label={t("schedule-cancel")} onClick={() => void backend.setSchedule(null)}>
            <ClearIcon aria-hidden />
          </IconButton>
        )}
      </div>
      {cue && cue.length > 0 && view.remainingMs !== null && (state === "running" || state === "paused") && (
        <CueProgress view={view} lengthMs={cue.length * 1000} />
      )}
    </section>
  );
}

/**
 * Vạch tiến độ của cue, tự chạy tiếp từ con số lõi vừa gửi mà không vẽ lại React.
 * Bốn lần mỗi giây là đủ thấy nó chạy. Hiệu ứng CSS thì bắt máy vẽ 60 lần mỗi giây suốt chương trình.
 * Số giây còn lại đã có ở đồng hồ bên cạnh, nên trình đọc màn hình bỏ qua vạch này.
 */
function CueProgress({ view, lengthMs }: { view: PlaybackView; lengthMs: number }) {
  const bar = useRef<HTMLSpanElement>(null);
  useLayoutEffect(() => {
    const from = performance.now();
    const draw = () => {
      const left = (view.remainingMs ?? 0) - (view.state === "running" ? performance.now() - from : 0);
      bar.current!.style.transform = `scaleX(${Math.min(1, Math.max(0, 1 - left / lengthMs))})`;
    };
    draw();
    if (view.state !== "running") return;
    const timer = setInterval(draw, 250);
    return () => clearInterval(timer);
  }, [view, lengthMs]);
  return <span ref={bar} className="cue-progress" aria-hidden />;
}

function AlarmTime({ view }: { view: PlaybackView }) {
  const { at, repeat, remainingMs } = view.schedule!;
  const seconds = useCountdown(remainingMs, true, view);
  const time = repeat === "hourly" ? `··:${dayClock(at).slice(3)}` : dayClock(at);
  return (
    <span>
      {time} · {t("schedule-left", { time: length(seconds ?? 0) })}
    </span>
  );
}
