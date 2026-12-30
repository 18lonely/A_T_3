import { useEffect, useState } from "react";
import type { PlaybackView } from "../shared/bindings/PlaybackView";
import type { Surface } from "../shared/bindings/Surface";
import { goesEarly, isPlaying, useCountdown, waitsForGo } from "../shared/countdown";
import { clock, length } from "../shared/format";
import { t } from "../shared/i18n";
import { GoIcon, PauseIcon, PlayIcon, StopIcon, WaitGoIcon } from "../shared/icons";
import type { TabletBackend } from "./backend";

/** Thanh phát, có mặt ở mọi trang để lúc nào cũng thấy đồng hồ và bấm được GO. */
export function Transport(props: {
  surface: Surface;
  playback: PlaybackView;
  backend: TabletBackend;
  onError: (title: string, error: unknown) => void;
}) {
  const { surface, playback, backend, onError } = props;
  const { state } = playback;
  const active = state === "running" || state === "looping";
  const waiting = waitsForGo(playback);
  const seconds = useCountdown(playback.remainingMs, active, playback);
  const index = surface.cues.findIndex((cue) => cue.id === playback.cue);
  const cue = surface.cues[index];
  const playing = isPlaying(playback);
  const early = goesEarly(playback, cue?.after);
  const next = surface.cues[index + 1] ?? (playback.repeat ? surface.cues[0] : undefined);
  const run = (cmd: string, options?: { held?: string | null }) =>
    void backend.plan(cmd, options).catch((error) => onError(t("play-failed"), error));
  const empty = surface.cues.length === 0;
  return (
    <header className="transport" data-state={state}>
      <button type="button" disabled={empty || state === "holding"} onClick={() => run(active ? "pause" : "play")}>
        {active ? <PauseIcon className="swap" aria-hidden /> : <PlayIcon className="swap" aria-hidden />}
        {t(active ? "play-pause" : state === "paused" ? "play-resume" : "play-start")}
      </button>
      <button
        type="button"
        className="go"
        data-ready={waiting}
        disabled={empty || (playing && !waiting && !early)}
        // Gửi kèm cue đang phát mà người bấm thấy, để hai máy cùng bấm chỉ đi một cue (TC-12).
        onClick={(event) => event.detail < 2 && run("go", { held: playing ? playback.cue : null })}
      >
        <GoIcon aria-hidden />
        GO
      </button>
      <button type="button" disabled={!playing} onClick={() => run("stop")}>
        <StopIcon aria-hidden />
        {t("play-stop")}
      </button>
      <button
        type="button"
        disabled={!cue}
        aria-pressed={cue !== undefined && cue.after !== "continue"}
        onClick={() => run(cue?.after === "continue" ? "waiton" : "waitoff")}
      >
        <WaitGoIcon aria-hidden />
        {t("play-wait")}
      </button>
      <div className="now">
        {cue ? (
          <>
            <span className="now-time" role="timer">
              {state === "holding" ? <b className="hold">{t("play-hold")}</b> : length(seconds ?? 0)}
            </span>
            <span className="now-cue">
              <b>
                {index + 1}/{surface.cues.length} · {cue.name}
              </b>
              <small>
                {state === "looping" && `${t("play-looping")} · `}
                {state === "paused" && `${t("play-paused")} · `}
                {next ? t("play-next", { name: next.name }) : t("play-last")}
              </small>
            </span>
          </>
        ) : (
          <span className="now-cue">
            <b>{surface.name ?? t("tablet-no-plan")}</b>
            <small>{surface.name ? (empty ? t("play-no-cue") : t("play-idle", { number: 1 })) : t("tablet-no-plan-help")}</small>
          </span>
        )}
      </div>
      <Clock />
    </header>
  );
}

function Clock() {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 250);
    return () => clearInterval(timer);
  }, []);
  return <time className="clock">{clock(now)}</time>;
}
