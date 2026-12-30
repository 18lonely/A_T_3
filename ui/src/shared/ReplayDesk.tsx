import { useContext, useEffect, useRef, useState, type PointerEvent, type ReactNode } from "react";
import type { ReplaySetup } from "./bindings/ReplaySetup";
import type { ReplayState } from "./bindings/ReplayState";
import { useLatest } from "./Fader";
import { t } from "./i18n";
import {
  DoneIcon,
  FastBackwardIcon,
  FastForwardIcon,
  NextCueIcon,
  NowIcon,
  PauseIcon,
  PlayBackwardIcon,
  PlayIcon,
  PreviousCueIcon,
  ProgramIcon,
  QuadIcon,
  RecordIcon,
  ReplayIcon,
  StopIcon,
  SwapIcon,
} from "./icons";
import { LevelContext } from "./levels";
import { GuardedButton } from "./Outputs";
import { cameraName, cameraNumbers, current, REPLAY_KEYS, REPLAY_TIMES, timecode, type SendReplay } from "./replay";
import { Segmented } from "./ui";

/** Bật tắt ghi replay. Dừng ghi là mất đoạn đang diễn ra, nên phải bấm hai lần. */
export function ReplayRecord(props: { recording: boolean; disabled: boolean; send: SendReplay }) {
  const { recording, disabled, send } = props;
  return (
    <GuardedButton
      label="REPLAY REC"
      confirm={t(recording ? "replay-rec-off" : "replay-rec-on")}
      state={t(recording ? "output-recording-is-on" : "output-is-off")}
      on={recording}
      tone="live"
      icon={<RecordIcon aria-hidden />}
      disabled={disabled}
      onPress={() => send({ cmd: "rec", value: !recording })}
    />
  );
}

/** Replay nhanh: một chạm là camera đó cùng N giây gần nhất lên hình (FR-45). */
export function QuickReplay(props: {
  setup: ReplaySetup;
  recording: boolean;
  disabled: boolean;
  /** Camera cho ba phím tắt. `null` ở nơi không có bàn phím. */
  selected: number | null;
  onSelect: (camera: number) => void;
  send: SendReplay;
}) {
  const { setup, recording, disabled, selected, onSelect, send } = props;
  const times = REPLAY_TIMES[setup.times];
  return (
    <div className="quick">
      {!recording && !disabled && <p className="warn">{t("outcome-notRecording")}</p>}
      <ul>
        {cameraNumbers(setup).map((camera) => {
          const name = cameraName(setup, camera);
          return (
            <li key={camera} data-selected={selected === camera}>
              {selected === null ? (
                <span className="quick-name">{name}</span>
              ) : (
                <button
                  type="button"
                  className="quick-name"
                  aria-pressed={selected === camera}
                  title={t("replay-select-help")}
                  onClick={() => onSelect(camera)}
                >
                  {name}
                </button>
              )}
              {times.map((seconds, index) => (
                <button
                  key={seconds}
                  type="button"
                  className="quick-time"
                  disabled={disabled || !recording}
                  aria-label={t("replay-quick", { name, seconds })}
                  // Bấm đúp mà phát hai lần thì đoạn replay bị cắt lại từ đầu.
                  onClick={(event) => {
                    if (event.detail > 1) return;
                    onSelect(camera);
                    send({ cmd: "quick", value: { camera, seconds } });
                  }}
                >
                  {t("replay-seconds", { seconds })}
                  {selected === camera && <kbd>{[",", ".", "/"][index]}</kbd>}
                </button>
              ))}
            </li>
          );
        })}
      </ul>
      <button type="button" className="quick-stop" disabled={disabled} onClick={() => send({ cmd: "stop" })}>
        <StopIcon aria-hidden />
        {t("replay-stop")}
        {selected !== null && <kbd>Esc</kbd>}
      </button>
    </div>
  );
}

/** Giây của mốc ứng với một phím, `null` nếu không phải phím replay. */
export function quickSeconds(code: string, setup: ReplaySetup): number | null {
  const index = REPLAY_KEYS.indexOf(code as (typeof REPLAY_KEYS)[number]);
  return index < 0 ? null : REPLAY_TIMES[setup.times][index]!;
}

/** Bàn replay của vMix 30 (FR-46). */
export function ReplayDesk(props: { replay: ReplayState; setup: ReplaySetup; disabled: boolean; send: SendReplay }) {
  const { replay, setup, disabled, send } = props;
  const { camera, speed } = current(replay);
  const pressed = { disabled };
  const press = (label: string, icon: ReactNode, command: Parameters<SendReplay>[0], text?: string, on?: boolean) => (
    <button
      type="button"
      title={label}
      aria-label={label}
      aria-pressed={on}
      onClick={(event) => event.detail < 2 && send(command)}
      {...pressed}
    >
      {icon}
      {text}
    </button>
  );
  return (
    <div className="desk">
      <Screen replay={replay} setup={setup} />

      <h4>{t("replay-group-source")}</h4>
      <div className="desk-row">
        <Segmented
          label={t("replay-channel")}
          value={replay.channel}
          options={[
            { value: "A", label: "A" },
            { value: "B", label: "B" },
            { value: "AB", label: "A+B" },
          ]}
          onChange={(channel) => send({ cmd: channel === "A" ? "cha" : channel === "B" ? "chb" : "chab" })}
        />
        {press(t("replay-swap"), <SwapIcon aria-hidden />, { cmd: "swap" })}
        {press(t("replay-quad"), <QuadIcon aria-hidden />, { cmd: "quad", value: replay.quad === null ? null : !replay.quad }, "QUAD", replay.quad ?? undefined)}
      </div>
      <div className="desk-row">
        {press(t("replay-live-help"), <ProgramIcon aria-hidden />, { cmd: "live" }, "LIVE", replay.live)}
        {press(t("replay-recorded-help"), <ReplayIcon aria-hidden />, { cmd: "recorded" }, t("replay-recorded"), !replay.live)}
        {press(t("replay-now-help"), <NowIcon aria-hidden />, { cmd: "now" }, "NOW")}
      </div>

      <section className="desk-angles" aria-label={t("replay-angles")}>
        {cameraNumbers(setup).map((number) => (
          <button
            key={number}
            type="button"
            aria-pressed={camera === number}
            onClick={() => send({ cmd: "cam", value: number })}
            {...pressed}
          >
            <b>{number}</b>
            <span>{setup.names[String(number)]}</span>
          </button>
        ))}
      </section>

      <h4>{t("replay-group-play")}</h4>
      <Speed speed={speed} disabled={disabled} send={send} />

      <div className="desk-row desk-transport">
        {press(t("replay-rew"), <FastBackwardIcon aria-hidden />, { cmd: "rew", value: 5 })}
        {press(t("replay-backward"), <PlayBackwardIcon aria-hidden />, { cmd: "backward" })}
        {press(
          t("replay-playpause"),
          <>
            <PlayIcon aria-hidden />
            <PauseIcon aria-hidden />
          </>,
          { cmd: "playpause" },
        )}
        {press(t("replay-forward"), <PlayIcon aria-hidden />, { cmd: "forward" })}
        {press(t("replay-ff"), <FastForwardIcon aria-hidden />, { cmd: "ff", value: 5 })}
      </div>
      <Jog disabled={disabled} send={send} />
      <Shuttle disabled={disabled} send={send} />

      <h4>{t("replay-group-clip")}</h4>
      <section className="desk-marks" aria-label={t("replay-marks")}>
        {press(t("replay-markin"), null, { cmd: "markin" }, "IN")}
        {press(t("replay-markout"), null, { cmd: "markout" }, "OUT")}
        {press(t("replay-markcancel"), null, { cmd: "markcancel" }, t("replay-markcancel-short"))}
        {REPLAY_TIMES[setup.times].map((seconds) => (
          <button key={seconds} type="button" title={t("replay-markinout", { seconds })} onClick={() => send({ cmd: "markinout", value: seconds })} {...pressed}>
            {t("replay-last-seconds", { seconds })}
          </button>
        ))}
      </section>
      <section className="desk-row" aria-label={t("replay-events")}>
        {press(t("replay-prev"), <PreviousCueIcon aria-hidden />, { cmd: "prev" })}
        {press(t("replay-next"), <NextCueIcon aria-hidden />, { cmd: "next" })}
        {press(t("replay-playsel"), <PlayIcon aria-hidden />, { cmd: "playsel" }, t("replay-playsel-short"))}
        {press(t("replay-playselout"), <ProgramIcon aria-hidden />, { cmd: "playselout" }, t("replay-playselout-short"))}
        {press(t("replay-playlastout"), <ProgramIcon aria-hidden />, { cmd: "playlastout" }, t("replay-playlastout-short"))}
      </section>
    </div>
  );
}

/** Màn hình trạng thái của bàn replay. */
function Screen({ replay, setup }: { replay: ReplayState; setup: ReplaySetup }) {
  const store = useContext(LevelContext)!;
  const a = useRef<HTMLTimeElement>(null);
  const b = useRef<HTMLTimeElement>(null);
  useEffect(() => {
    // Mã giờ đổi liên tục, nên ghi thẳng vào trang thay vì vẽ lại cả bàn.
    const draw = () => {
      const [first, second] = store.times();
      a.current!.textContent = timecode(first);
      b.current!.textContent = timecode(second);
    };
    draw();
    return store.subscribe(draw);
  }, [store]);
  const row = (name: "A" | "B", ref: typeof a, camera: number, speed: number, events: number) => (
    <div className="screen-row" data-active={replay.channel.includes(name)}>
      <b>{name}</b>
      <span>{cameraName(setup, camera)}</span>
      <time ref={ref} />
      <span>{speed}%</span>
      <span className="muted">{t("replay-list", { number: events })}</span>
    </div>
  );
  return (
    <div className="screen" role="status" aria-live="off">
      <div className="screen-head">
        <span className="tag" data-live={replay.live}>
          {t(replay.live ? "replay-is-live" : "replay-is-recorded")}
        </span>
        <span className="tag" data-tally={replay.recording ? "program" : undefined}>
          {t(replay.recording ? "replay-is-recording" : "replay-not-recording")}
        </span>
        {replay.quad && <span className="tag">QUAD</span>}
      </div>
      {row("A", a, replay.cameraA, replay.speedA, replay.eventsA)}
      {row("B", b, replay.cameraB, replay.speedB, replay.eventsB)}
    </div>
  );
}

const SPEEDS = [25, 33, 50, 75, 100];

function Speed({ speed, disabled, send }: { speed: number; disabled: boolean; send: SendReplay }) {
  const [draft, setDraft] = useState<number | null>(null);
  const push = useLatest((value) => send({ cmd: "speed", value }));
  useEffect(() => {
    if (draft === null) return;
    const timer = setTimeout(() => setDraft(null), draft === speed ? 0 : 1200);
    return () => clearTimeout(timer);
  }, [draft, speed]);
  const shown = draft ?? speed;
  const set = (value: number) => {
    setDraft(value);
    push(value);
  };
  return (
    <section className="desk-speed" aria-label={t("replay-speed")}>
      <label>
        <span>{t("replay-speed")}</span>
        <input type="range" min={5} max={100} step={1} value={shown} disabled={disabled} aria-valuetext={`${shown}%`} onChange={(event) => set(Number(event.target.value))} />
        <b>{shown}%</b>
      </label>
      <div className="desk-row">
        <button type="button" disabled={disabled} aria-label={t("replay-slower")} title={t("replay-slower")} onClick={() => send({ cmd: "speedstep", value: -5 })}>
          −5
        </button>
        {SPEEDS.map((value) => (
          <button key={value} type="button" disabled={disabled} aria-pressed={shown === value} onClick={() => set(value)}>
            {value}%
          </button>
        ))}
        <button type="button" disabled={disabled} aria-label={t("replay-faster")} title={t("replay-faster")} onClick={() => send({ cmd: "speedstep", value: 5 })}>
          +5
        </button>
        <button type="button" disabled={disabled} title={t("replay-updspeed-help")} onClick={() => send({ cmd: "updspeed" })}>
          <DoneIcon aria-hidden />
          {t("replay-updspeed")}
        </button>
      </div>
    </section>
  );
}

/** Quãng kéo ứng với một khung hình. */
const JOG_PIXELS = 10;

/** Bánh jog: kéo ngang để nhích từng khung. */
function Jog({ disabled, send }: { disabled: boolean; send: SendReplay }) {
  const wheel = useRef<HTMLDivElement>(null);
  const drag = useRef<{ x: number; frames: number } | null>(null);
  const turned = useRef(0);
  const queued = useRef(0);
  const flush = useLatest(() => {
    const frames = queued.current;
    queued.current = 0;
    if (frames !== 0) send({ cmd: "jog", value: frames });
  });
  const move = (frames: number) => {
    if (frames === 0) return;
    queued.current += frames;
    turned.current += frames;
    wheel.current!.style.backgroundPositionX = `${turned.current * JOG_PIXELS}px`;
    flush(turned.current);
  };
  const drop = () => (drag.current = null);
  return (
    <div className="spinner">
      <span>{t("replay-jog")}</span>
      <div
        ref={wheel}
        className="jog"
        role="slider"
        tabIndex={disabled ? -1 : 0}
        aria-label={t("replay-jog-help")}
        title={t("replay-jog-help")}
        aria-valuenow={0}
        aria-disabled={disabled}
        onPointerDown={(event) => {
          if (disabled) return;
          event.currentTarget.setPointerCapture(event.pointerId);
          drag.current = { x: event.clientX, frames: 0 };
        }}
        onPointerMove={(event) => {
          if (!drag.current) return;
          const frames = Math.trunc((event.clientX - drag.current.x) / JOG_PIXELS);
          move(frames - drag.current.frames);
          drag.current.frames = frames;
        }}
        onPointerUp={drop}
        onPointerCancel={drop}
        onKeyDown={(event) => {
          const step = { ArrowRight: 1, ArrowLeft: -1 }[event.key];
          if (!step || disabled) return;
          event.preventDefault();
          move(step);
        }}
      />
    </div>
  );
}

const SHUTTLE_STEPS = 6;
/** Đang giữ thì nhắc lại, để lõi biết tay còn ở trên cần. */
const KEEP = 300;

/** Shuttle có lò xo: kéo khỏi giữa để chạy, thả tay thì tạm dừng. */
function Shuttle({ disabled, send }: { disabled: boolean; send: SendReplay }) {
  const [step, setStep] = useState(0);
  const now = useRef({ step: 0, held: false, send });
  now.current.send = send;
  const go = (next: number) => {
    if (next === now.current.step) return;
    now.current.step = next;
    setStep(next);
    now.current.send({ cmd: "shuttle", value: next });
  };
  const release = () => {
    if (!now.current.held) return;
    now.current.held = false;
    go(0);
  };
  useEffect(() => {
    if (step === 0) return;
    const timer = setInterval(() => now.current.send({ cmd: "shuttle", value: now.current.step }), KEEP);
    return () => clearInterval(timer);
  }, [step]);
  // Đóng bảng trong lúc đang giữ thì cũng là thả.
  useEffect(() => () => release(), []);
  const follow = (event: PointerEvent<HTMLElement>) => {
    const box = event.currentTarget.getBoundingClientRect();
    const part = ((event.clientX - box.left) / box.width) * 2 - 1;
    const size = Math.min(1, Math.max(-1, part)) * (SHUTTLE_STEPS + 0.5);
    // Chừa một khoảng ở giữa, để chạm nhẹ chưa chạy.
    go(Math.abs(size) < 0.5 ? 0 : Math.round(size) || Math.sign(size));
  };
  return (
    <div className="spinner">
      <span>{t("replay-shuttle")}</span>
      <div
        className="shuttle"
        role="slider"
        tabIndex={disabled ? -1 : 0}
        aria-label={t("replay-shuttle-help")}
        title={t("replay-shuttle-help")}
        aria-valuemin={-SHUTTLE_STEPS}
        aria-valuemax={SHUTTLE_STEPS}
        aria-valuenow={step}
        aria-disabled={disabled}
        onPointerDown={(event) => {
          if (disabled) return;
          event.currentTarget.setPointerCapture(event.pointerId);
          now.current.held = true;
          follow(event);
        }}
        onPointerMove={(event) => now.current.held && follow(event)}
        onPointerUp={release}
        onPointerCancel={release}
        onLostPointerCapture={release}
      >
        <i style={{ left: `${50 + (step / SHUTTLE_STEPS) * 46}%` }} data-held={step !== 0}>
          {t(`shuttle-${Math.abs(step)}`)}
        </i>
      </div>
    </div>
  );
}
