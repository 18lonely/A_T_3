import { useEffect, useRef, useState, type CSSProperties, type KeyboardEvent, type PointerEvent, type ReactNode } from "react";
import type { PtzBackend } from "./backend";
import type { CameraView } from "./bindings/CameraView";
import type { Problem } from "./bindings/Problem";
import type { PtzCommand } from "./bindings/PtzCommand";
import { useLatest } from "./Fader";
import { t } from "./i18n";
import {
  ArrowIcon,
  BusyIcon,
  DoneIcon,
  HomeIcon,
  JoystickIcon,
  MockModeIcon,
  PinIcon,
  StopIcon,
  StoreIcon,
  TallyLightIcon,
  WarningIcon,
  ZoomInIcon,
  ZoomOutIcon,
} from "./icons";
import { ARROWS, cameraBlocked, Hold, STILL, type Way } from "./ptz";
import { TrackBox } from "./TrackBox";
import { Segmented, useStored } from "./ui";

/** Quay mũi tên lên theo từng hướng. */
const TURN: Record<string, number> = { up: 0, upright: 45, right: 90, downright: 135, down: 180, downleft: 225, left: 270, upleft: 315 };
/** Chờ chọn số để lưu. */
const STORE_WAIT = 8000;

/** Một bộ giữ cho mỗi camera. Rời trang bằng cách nào thì cũng thả tay. */
function useHold(backend: PtzBackend, camera: string, onError: (error: unknown) => void): Hold {
  const now = useRef({ backend, onError });
  now.current = { backend, onError };
  const [hold, setHold] = useState<Hold | null>(null);
  // Lỗi khi đang giữ tới mỗi nhịp một lần, chỉ báo lần đầu.
  const failed = useRef(false);
  const own = hold ?? new Hold(() => {});
  useEffect(() => {
    const made = new Hold((order) => {
      const still = [order.pan, order.tilt, order.zoom, order.focus].every((value) => value === 0);
      now.current.backend.ptzHold(camera, order).then(
        () => (failed.current = false),
        (error) => {
          // Máy tính bảng rớt mạng thì cả trang đã báo rồi.
          const lost = (error as Problem).outcome === "unknown";
          if (!failed.current && !still && !lost) now.current.onError(error);
          failed.current = !still;
        },
      );
    });
    setHold(made);
    const hidden = () => document.hidden && made.dropAll();
    window.addEventListener("blur", made.dropAll);
    window.addEventListener("pagehide", made.dropAll);
    document.addEventListener("visibilitychange", hidden);
    return () => {
      made.dropAll();
      window.removeEventListener("blur", made.dropAll);
      window.removeEventListener("pagehide", made.dropAll);
      document.removeEventListener("visibilitychange", hidden);
    };
  }, [camera]);
  return own;
}

/** Nút giữ để chạy, thả để dừng. Dùng được bằng chuột, ngón tay và bàn phím. */
function HoldButton(props: { id: string; way: Way; hold: Hold; label: string; disabled: boolean; children: ReactNode }) {
  const { id, way, hold, label, disabled } = props;
  const [down, setDown] = useState(false);
  const start = () => {
    hold.set(id, way);
    setDown(true);
  };
  const end = () => {
    hold.drop(id);
    setDown(false);
  };
  // Nút bị khóa giữa chừng thì trình duyệt không báo thả tay.
  useEffect(() => {
    if (disabled) end();
  }, [disabled]);
  useEffect(() => () => hold.drop(id), [hold, id]);
  const key = (event: KeyboardEvent) => event.code === "Space" || event.code === "Enter";
  return (
    <button
      type="button"
      className="press-hold"
      data-down={down}
      disabled={disabled}
      title={label}
      aria-label={label}
      onPointerDown={(event) => {
        if (event.button !== 0) return;
        event.currentTarget.setPointerCapture?.(event.pointerId);
        start();
      }}
      onPointerUp={end}
      onPointerCancel={end}
      onLostPointerCapture={end}
      onContextMenu={(event) => event.preventDefault()}
      onKeyDown={(event) => {
        if (!key(event)) return;
        // Ở đây phím cách là giữ nút, không phải phím tắt vMix.
        event.preventDefault();
        event.stopPropagation();
        if (!event.repeat) start();
      }}
      onKeyUp={(event) => key(event) && end()}
      onBlur={end}
    >
      {props.children}
    </button>
  );
}

/** Cần ảo có lò xo (FR-56): kéo càng xa quay càng nhanh, thả tay thì về giữa và camera dừng. */
export function Stick(props: { label: string; disabled: boolean; onMove: (x: number, y: number) => void; onDrop: () => void }) {
  const { disabled } = props;
  const [knob, setKnob] = useState({ x: 0, y: 0 });
  const held = useRef(false);
  const drop = () => {
    if (!held.current) return;
    held.current = false;
    setKnob({ x: 0, y: 0 });
    props.onDrop();
  };
  const latest = useRef(drop);
  latest.current = drop;
  useEffect(() => {
    if (disabled) latest.current();
  }, [disabled]);
  useEffect(() => {
    const away = () => latest.current();
    window.addEventListener("blur", away);
    return () => {
      window.removeEventListener("blur", away);
      away();
    };
  }, []);
  const follow = (event: PointerEvent<HTMLElement>) => {
    const box = event.currentTarget.getBoundingClientRect();
    const reach = box.width / 2 - 22;
    let x = (event.clientX - box.left - box.width / 2) / reach;
    let y = (box.top + box.height / 2 - event.clientY) / reach;
    const far = Math.hypot(x, y);
    if (far > 1) [x, y] = [x / far, y / far];
    setKnob({ x, y });
    // Vùng chết nhỏ, và nhạy hơn ở gần giữa để quay chậm cho mượt.
    const shape = (value: number) => (Math.abs(value) < 0.08 ? 0 : Math.sign(value) * Math.abs(value) ** 1.5);
    props.onMove(shape(x), shape(y));
  };
  return (
    <div
      className="stick"
      role="application"
      aria-label={props.label}
      title={props.label}
      aria-disabled={disabled}
      data-held={held.current}
      style={{ "--x": knob.x, "--y": -knob.y } as CSSProperties}
      onPointerDown={(event) => {
        if (disabled || event.button !== 0) return;
        event.currentTarget.setPointerCapture?.(event.pointerId);
        held.current = true;
        follow(event);
      }}
      onPointerMove={(event) => held.current && follow(event)}
      onPointerUp={drop}
      onPointerCancel={drop}
      onLostPointerCapture={drop}
      onContextMenu={(event) => event.preventDefault()}
    >
      <i />
    </div>
  );
}

function StateTag({ camera }: { camera: CameraView }) {
  const { state } = camera;
  const Icon = { ready: DoneIcon, checking: BusyIcon, mock: MockModeIcon, locked: PinIcon }[state as string] ?? WarningIcon;
  const bad = state !== "ready" && state !== "checking";
  return (
    <span className="tag" data-warn={bad} title={[t(`camera-${state}-help`), camera.detail].filter(Boolean).join("\n")}>
      <Icon aria-hidden />
      {t(`camera-${state}`)}
    </span>
  );
}

/** Bảng điều khiển một camera (S09, T07). Dùng chung cho app và máy tính bảng. */
export function PtzCard(props: {
  backend: PtzBackend;
  camera: CameraView;
  /** MIDI và joystick đang điều khiển camera này. */
  active: boolean;
  /** Ô chọn camera. */
  picker: ReactNode;
  onError: (title: string, error: unknown) => void;
}) {
  const { backend, camera, active, onError } = props;
  const [style, setStyle] = useStored<"arrows" | "stick">("ptz-style", "arrows");
  const fail = (error: unknown) => onError(t("ptz-failed", { name: camera.name }), error);
  const hold = useHold(backend, camera.id, fail);
  const [storing, setStoring] = useState(false);
  /** Preset đang chờ đồng ý tạo input ảo trong vMix (UC-14). */
  const [asking, setAsking] = useState<number | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const disabled = cameraBlocked(camera);
  const run = (command: PtzCommand) => backend.ptzCommand(camera.id, command);
  const push = useLatest((value) => void run({ cmd: "speed", value }).catch(fail));
  const [draft, setDraft] = useState<number | null>(null);
  useEffect(() => {
    if (draft === null) return;
    const timer = setTimeout(() => setDraft(null), draft === camera.speed ? 0 : 1200);
    return () => clearTimeout(timer);
  }, [draft, camera.speed]);
  const speed = draft ?? camera.speed;

  useEffect(() => {
    if (!storing || asking !== null) return;
    const timer = setTimeout(() => setStoring(false), STORE_WAIT);
    return () => clearTimeout(timer);
  }, [storing, asking]);
  useEffect(() => {
    if (!note) return;
    const timer = setTimeout(() => setNote(null), 4000);
    return () => clearTimeout(timer);
  }, [note]);
  useEffect(() => {
    setStoring(false);
    setAsking(null);
    setNote(null);
  }, [camera.id]);

  const store = (number: number, create: boolean) => {
    setStoring(false);
    setAsking(null);
    run({ cmd: "store", value: { number, create } }).then(
      () => setNote(t("ptz-stored", { number })),
      (error) => {
        // Input ảo vừa bị xóa trong vMix, nên lõi hỏi lại.
        if ((error as Problem).outcome === "willCreateInput") setAsking(number);
        else fail(error);
      },
    );
  };
  const press = (number: number, saved: boolean) => {
    if (!storing) return void run({ cmd: "preset", value: number }).catch(fail);
    if (saved) store(number, false);
    else setAsking(number);
  };
  const button = (id: string, way: Way, icon: ReactNode, text?: string) => (
    <HoldButton key={id} id={id} way={way} hold={hold} label={t(`ptz-${id}`)} disabled={disabled}>
      {icon}
      {text}
    </HoldButton>
  );
  const home = (
    <button key="home" type="button" className="ptz-home" disabled={disabled} title={t("ptz-home")} aria-label={t("ptz-home")} onClick={(event) => event.detail < 2 && void run({ cmd: "home" }).catch(fail)}>
      <HomeIcon aria-hidden />
    </button>
  );

  return (
    <section className="ptz-card" aria-label={camera.name} data-tally={camera.lit} data-active={active}>
      <header>
        {props.picker}
        <StateTag camera={camera} />
        {/* Luôn có mặt, để các nút bên dưới không nhảy chỗ đúng lúc camera lên hình. */}
        {!camera.vmix && (
          <span className="tag" data-tally={camera.lit === "off" ? undefined : camera.lit} title={t("ptz-light")}>
            <TallyLightIcon aria-hidden />
            {t(`tally-lit-${camera.lit}`)}
          </span>
        )}
        <button
          type="button"
          className="ptz-active"
          aria-pressed={active}
          title={t(active ? "ptz-is-active" : "ptz-make-active")}
          aria-label={t(active ? "ptz-is-active" : "ptz-make-active")}
          onClick={() => !active && void run({ cmd: "select" }).catch(fail)}
        >
          <JoystickIcon aria-hidden />
        </button>
      </header>
      {disabled && <p className="warn ptz-why">{t(`camera-${camera.state}-help`)}</p>}
      <TrackBox camera={camera} run={run} onError={fail} />
      <div className="ptz-body">
        {style === "arrows" ? (
          <div className="ptz-arrows">
            {ARROWS.map((arrow) =>
              arrow ? button(arrow.id, arrow.way, <ArrowIcon aria-hidden style={{ rotate: `${TURN[arrow.id]}deg` }} />) : home,
            )}
          </div>
        ) : (
          <div className="ptz-stick">
            <Stick
              label={t("ptz-stick-help")}
              disabled={disabled}
              onMove={(x, y) => hold.set("stick", [x, y, 0, 0])}
              onDrop={() => hold.set("stick", STILL)}
            />
            {home}
          </div>
        )}
        <div className="ptz-lens">
          {button("zoomin", [0, 0, 1, 0], <ZoomInIcon aria-hidden />, "ZOOM +")}
          {button("zoomout", [0, 0, -1, 0], <ZoomOutIcon aria-hidden />, "ZOOM −")}
          {button("focusfar", [0, 0, 0, 1], null, t("ptz-far"))}
          {button("focusnear", [0, 0, 0, -1], null, t("ptz-near"))}
          <button type="button" disabled={disabled} title={t("ptz-focusauto")} aria-label={t("ptz-focusauto")} onClick={() => void run({ cmd: "focusauto" }).catch(fail)}>
            AF
          </button>
        </div>
      </div>
      <button type="button" className="ptz-stop" title={t("ptz-stop-help")} aria-label={t("ptz-stop")} disabled={disabled} onClick={() => void run({ cmd: "stop" }).catch(fail)}>
        <StopIcon aria-hidden />
        {t("ptz-stop")}
      </button>
      <label className="ptz-speed">
        <span>{t("ptz-speed")}</span>
        <input
          type="range"
          min={1}
          max={100}
          value={speed}
          aria-valuetext={`${speed}%`}
          onChange={(event) => {
            const value = Number(event.target.value);
            setDraft(value);
            push(value);
          }}
        />
        <b>{speed}%</b>
      </label>
      <div className="ptz-presets" role="group" aria-label={t("ptz-presets")} data-storing={storing}>
        {camera.presets.map(({ number, name, saved }) => (
          <button
            key={number}
            type="button"
            disabled={disabled || (!saved && !storing)}
            title={t(storing ? "ptz-store-here" : saved ? "ptz-recall" : "ptz-not-saved", { number })}
            aria-label={[t(storing ? "ptz-store-here" : "ptz-recall", { number }), name].filter(Boolean).join(", ")}
            onClick={(event) => event.detail < 2 && press(number, saved)}
          >
            <b>{number}</b>
            <span>{name}</span>
          </button>
        ))}
        <button type="button" className={storing ? "armed" : undefined} aria-pressed={storing} disabled={disabled} title={t("ptz-store-help")} onClick={() => setStoring(!storing)}>
          <StoreIcon aria-hidden />
          STORE
        </button>
      </div>
      {asking !== null && (
        <div className="ptz-ask" ref={intoView} role="alertdialog" aria-label={t("ptz-create-title", { number: asking })}>
          <p>{t("ptz-create-body", { number: asking })}</p>
          <button type="button" onClick={() => (setAsking(null), setStoring(false))}>
            {t("action-cancel")}
          </button>
          <button type="button" className="primary" onClick={() => store(asking, true)}>
            {t("ptz-create")}
          </button>
        </div>
      )}
      <p className="ptz-note" role="status">
        {asking === null && (storing ? t("ptz-store-pick") : note)}
      </p>
      <footer>
        <Segmented
          label={t("ptz-style")}
          value={style}
          options={[
            { value: "arrows", label: t("ptz-style-arrows") },
            { value: "stick", label: t("ptz-style-stick") },
          ]}
          onChange={setStyle}
        />
        {camera.vmix ? (
          <span className="muted" title={t("ptz-light-vmix-help")}>
            {t("ptz-light-vmix")}
          </span>
        ) : (
          <span className="ptz-light">
            <TallyLightIcon aria-label={t("ptz-light")} />
            <Segmented
              label={t("ptz-light")}
              value={camera.light}
              options={[
                { value: "off", label: t("ptz-light-off") },
                { value: "on", label: t("ptz-light-on") },
                { value: "follow", label: t("ptz-light-follow") },
              ]}
              onChange={(value) => void run({ cmd: "light", value }).catch(fail)}
            />
          </span>
        )}
      </footer>
    </section>
  );
}

/** Bảng thường đang cuộn, nên câu hỏi vừa hiện phải tự vào tầm nhìn. */
const intoView = (element: HTMLElement | null) => element?.scrollIntoView({ block: "nearest" });

/** Hai camera cùng lúc, mỗi ô chọn camera riêng (UC-14). */
export function PtzPair(props: {
  backend: PtzBackend;
  cameras: CameraView[];
  shown: CameraView[];
  active: string | null;
  onPick: (slot: 0 | 1, id: string) => void;
  onError: (title: string, error: unknown) => void;
}) {
  return (
    <div className="ptz-pair" data-count={props.shown.length}>
      {props.shown.map((camera, slot) => (
        <PtzCard
          key={slot}
          backend={props.backend}
          camera={camera}
          active={camera.id === props.active}
          onError={props.onError}
          picker={
            <select aria-label={t("ptz-pick", { slot: slot + 1 })} value={camera.id} onChange={(event) => props.onPick(slot as 0 | 1, event.target.value)}>
              {props.cameras.map(({ id, name }) => (
                <option key={id} value={id}>
                  {name}
                </option>
              ))}
            </select>
          }
        />
      ))}
    </div>
  );
}

/** Nhớ hai camera đang hiện trên máy này. Chọn camera đang ở ô kia thì hai ô đổi chỗ. */
export function usePair(cameras: CameraView[], show: (cameras: CameraView[], a: string, b: string) => CameraView[]) {
  const [a, setA] = useStored<string>("ptz-a", "");
  const [b, setB] = useStored<string>("ptz-b", "");
  const shown = show(cameras, a, b);
  const pick = (slot: 0 | 1, id: string) => {
    const now = [shown[0]?.id ?? "", shown[1]?.id ?? ""];
    const other = 1 - slot;
    if (now[other] === id) now[other] = now[slot]!;
    now[slot] = id;
    setA(now[0]!);
    setB(now[1]!);
  };
  return { shown, pick };
}
