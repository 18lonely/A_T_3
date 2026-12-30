import type { Backend, ConsoleBackend, PtzBackend, ThumbBackend } from "../shared/backend";
import type { ConnectionView } from "../shared/bindings/ConnectionView";
import type { Levels } from "../shared/bindings/Levels";
import type { MixerView } from "../shared/bindings/MixerView";
import type { OutputId } from "../shared/bindings/OutputId";
import type { PlaybackView } from "../shared/bindings/PlaybackView";
import type { Problem } from "../shared/bindings/Problem";
import type { PtzView } from "../shared/bindings/PtzView";
import type { Surface } from "../shared/bindings/Surface";
import type { ThumbsView } from "../shared/bindings/ThumbsView";
import type { WebEvent } from "../shared/bindings/WebEvent";
import type { ScoreView } from "../shared/bindings/ScoreView";
import type { SportSpec } from "../shared/bindings/SportSpec";
import type { TickerView } from "../shared/bindings/TickerView";
import type { TitlesView } from "../shared/bindings/TitlesView";
import type { ScoreBackend } from "../shared/score";
import { applyPatch, switchFunction } from "./wire";

/** Trạng thái đường truyền tới app. Chỉ `live` mới được bấm. */
export type Link = "connecting" | "live" | "lost" | "signedOut";

export interface Snapshot {
  link: Link;
  surface: Surface | null;
  playback: PlaybackView | null;
  connection: ConnectionView | null;
  mixer: MixerView;
  ptz: PtzView;
  score: ScoreView | null;
  titles: TitlesView;
  ticker: TickerView | null;
}

export type SignInError = { error: "badPin"; left: number } | { error: "locked"; seconds: number } | { error: "noPin" | "offline" };

/** Lõi gửi một nhịp mỗi giây. Lâu hơn mức này không thấy gì thì đường truyền đã đứt. */
const SILENCE = 3500;
const RETRY = 1000;
const TIMEOUT = 5000;

export interface TabletBackend
  extends ConsoleBackend, PtzBackend, ThumbBackend, ScoreBackend, Pick<Backend, "toggleOverlay" | "selectCategory" | "watchLevels"> {
  watch(onChange: (snapshot: Snapshot) => void): () => void;
  /** Trả về lỗi, `null` là vào được. */
  signIn(pin: string): Promise<SignInError | null>;
  fire(buttonId: string, alt?: "restart" | "playpause"): Promise<void>;
  plan(cmd: string, options?: { held?: string | null; from?: string | null }): Promise<void>;
  /** Bật tắt một dòng overlay thêm. */
  toggleExtra(id: string): Promise<void>;
  /** Nhảy tới cue có số này trên màn hình. */
  jump(number: number): Promise<void>;
}

class Live {
  private snapshot: Snapshot = {
    link: "connecting",
    surface: null,
    playback: null,
    connection: null,
    mixer: { off: [], problem: null },
    ptz: { cameras: [], active: null },
    score: null,
    titles: { titles: [], inputs: [], closed: null },
    ticker: null,
  };
  private thumbs: ThumbsView | null = null;
  private listeners = new Set<(snapshot: Snapshot) => void>();
  private thumbListeners = new Set<(view: ThumbsView) => void>();
  private source: EventSource | null = null;
  private silence: ReturnType<typeof setTimeout> | undefined;
  private retry: ReturnType<typeof setTimeout> | undefined;

  constructor() {
    // Máy tính bảng ngủ dậy thì đường truyền cũ thường đã chết mà trình duyệt chưa biết.
    document.addEventListener("visibilitychange", () => {
      if (!document.hidden && this.listeners.size > 0 && this.snapshot.link !== "signedOut") this.open();
    });
  }

  private set(change: Partial<Snapshot>) {
    this.snapshot = { ...this.snapshot, ...change };
    for (const listener of this.listeners) listener(this.snapshot);
  }

  watch = (listener: (snapshot: Snapshot) => void) => {
    this.listeners.add(listener);
    listener(this.snapshot);
    if (this.listeners.size === 1) this.open();
    return () => {
      this.listeners.delete(listener);
      if (this.listeners.size === 0) this.close();
    };
  };
  watchThumbs = (listener: (view: ThumbsView) => void) => {
    this.thumbListeners.add(listener);
    if (this.thumbs) listener(this.thumbs);
    return () => void this.thumbListeners.delete(listener);
  };

  close() {
    clearTimeout(this.silence);
    clearTimeout(this.retry);
    this.source?.close();
    this.source = null;
  }

  signedOut() {
    this.close();
    this.set({ link: "signedOut" });
  }

  open = () => {
    this.close();
    const source = new EventSource("/api/events");
    this.source = source;
    const on = (type: WebEvent["type"], apply: (event: WebEvent) => void) =>
      source.addEventListener(type, (message) => {
        this.heard();
        apply(JSON.parse(message.data) as WebEvent);
      });
    on("surface", (event) => event.type === "surface" && this.set({ surface: event.data.surface }));
    on("playback", (event) => event.type === "playback" && this.set({ playback: event.data }));
    on("mixer", (event) => event.type === "mixer" && this.set({ mixer: event.data }));
    on("ptz", (event) => event.type === "ptz" && this.set({ ptz: event.data }));
    on("score", (event) => event.type === "score" && this.set({ score: event.data }));
    on("titles", (event) => event.type === "titles" && this.set({ titles: event.data }));
    on("ticker", (event) => event.type === "ticker" && this.set({ ticker: event.data }));
    on("vmix", (event) => {
      if (event.type === "vmix") this.set({ connection: applyPatch(this.snapshot.connection?.vmix?.inputs ?? [], event.data) });
    });
    on("thumbs", (event) => {
      if (event.type !== "thumbs") return;
      this.thumbs = event.data;
      for (const listener of this.thumbListeners) listener(event.data);
    });
    source.onerror = () => this.lost();
    this.heard(false);
  };

  private heard(live = true) {
    clearTimeout(this.silence);
    this.silence = setTimeout(() => this.lost(), SILENCE);
    if (live && this.snapshot.link !== "live") this.set({ link: "live" });
  }

  /** `EventSource` không cho biết mã lỗi, nên phải hỏi riêng xem còn đăng nhập không. */
  private async lost() {
    this.close();
    if (this.snapshot.link !== "connecting") this.set({ link: "lost" });
    const info = await fetch("/api/info", { signal: AbortSignal.timeout(TIMEOUT) })
      .then((answer) => answer.json() as Promise<{ signedIn: boolean }>)
      .catch(() => null);
    if (this.source || this.listeners.size === 0) return;
    if (info && !info.signedIn) return this.signedOut();
    if (!info) this.set({ link: "lost" });
    this.retry = setTimeout(this.open, RETRY);
  }
}

const live = new Live();

const unknown: Problem = { outcome: "unknown", detail: "" };

/**
 * Gửi một lệnh. Không bao giờ tự gửi lại (BR-38). Header riêng là bằng chứng yêu cầu đến từ
 * trang này chứ không phải từ một trang web khác mượn phiên đăng nhập.
 */
async function send(path: string, body: unknown, options: RequestInit = {}): Promise<void> {
  const answer = await fetch(path, {
    method: "POST",
    headers: { "Content-Type": "application/json", "X-RecMedia": "1" },
    body: JSON.stringify(body),
    signal: AbortSignal.timeout(TIMEOUT),
    ...options,
  }).catch(() => {
    throw unknown;
  });
  if (answer.ok) return;
  if (answer.status === 401) live.signedOut();
  const { error, reason, problem } = (await answer.json().catch(() => ({}))) as { error?: string; reason?: string; problem?: Problem };
  throw problem ?? reason ?? error ?? unknown;
}

/** Các tin giữ camera chưa được trả lời. */
const holding = new Set<AbortController>();
/** Mạng nghẽn thì đừng xếp thêm tin nhắc lại, trình duyệt chỉ mở được sáu đường tới một máy. */
const MAX_HOLDING = 3;

/**
 * Tin giữ camera. Tin dừng không được xếp sau các tin nhắc lại đang kẹt, nên hủy chúng trước. Lõi
 * bỏ tin cũ theo số thứ tự, nên hủy hay tới muộn đều không sao.
 */
const ptzHold: PtzBackend["ptzHold"] = async (camera, order) => {
  const still = [order.pan, order.tilt, order.zoom, order.focus].every((value) => value === 0);
  if (still) for (const old of holding) old.abort();
  else if (holding.size >= MAX_HOLDING) return;
  const own = new AbortController();
  holding.add(own);
  try {
    // `keepalive` để tin dừng vẫn đi khi trang vừa bị đóng.
    await send("/api/ptz/cmd", { camera, cmd: "move", ...order }, { signal: own.signal, keepalive: still });
  } catch (error) {
    if (!own.signal.aborted) throw error;
  } finally {
    holding.delete(own);
  }
};

const OUTPUT_FUNCTIONS: Record<OutputId, string> = {
  output2: "SetOutput2",
  output3: "SetOutput3",
  output4: "SetOutput4",
  external2: "SetOutputExternal2",
  fullscreen1: "SetOutputFullscreen",
  fullscreen2: "SetOutputFullscreen2",
};

const stripId = (strip: Parameters<Backend["setLevel"]>[0]) =>
  strip.type === "bus" ? `bus:${strip.bus}` : strip.type === "input" ? `input:${strip.key}` : `group:${strip.id}`;

let sports: Promise<SportSpec[]> | null = null;

export const httpBackend: TabletBackend = {
  sports() {
    // Danh sách không đổi trong lúc trang đang mở. Hỏng thì lần sau hỏi lại.
    sports ??= fetch("/api/score/sports", { signal: AbortSignal.timeout(TIMEOUT) }).then((answer) => {
      if (!answer.ok) throw unknown;
      return answer.json() as Promise<SportSpec[]>;
    });
    return sports.catch((error) => {
      sports = null;
      throw error;
    });
  },
  scoreOrder: (order) => send("/api/score/cmd", order),
  scoreEdit: (edit) => send("/api/score", edit),
  titleEdit: (edit) => send("/api/score/titles", edit),
  resendTitles: () => send("/api/score/titles", { resend: true }),
  tickerOrder: (order) => send("/api/ticker/cmd", order),
  setTickerTitle: (title) => send("/api/ticker", { title }),
  logoUrl: (side, logo) => `/score/logo/${side}.png?${logo}`,
  watch: live.watch,
  watchThumbs: live.watchThumbs,
  thumbUrl: (key, revision) => `/api/thumb/${encodeURIComponent(key)}?${revision}`,
  async signIn(pin) {
    try {
      const answer = await fetch("/api/auth", {
        method: "POST",
        headers: { "Content-Type": "application/json", "X-RecMedia": "1" },
        body: JSON.stringify({ pin }),
        signal: AbortSignal.timeout(TIMEOUT),
      });
      if (!answer.ok) return (await answer.json()) as SignInError;
    } catch {
      return { error: "offline" };
    }
    live.open();
    return null;
  },
  watchLevels(onLevels: (levels: Levels) => void) {
    const source = new EventSource("/api/events?only=levels");
    source.addEventListener("levels", (message) => {
      const event = JSON.parse(message.data) as WebEvent;
      if (event.type === "levels") onLevels(event.data);
    });
    return () => source.close();
  },

  fire: (buttonId, alt) => send("/api/fire", { buttonId, alt }),
  plan: (cmd, options) => send("/api/plan/cmd", { cmd, ...options }),
  jump: (number) => send("/api/plan/cmd", { cmd: "cue", value: number }),
  toggleOverlay: (channel) => send("/api/fire", { buttonId: `ovl:${channel}` }),
  toggleExtra: (id) => send("/api/fire", { buttonId: `extra:${id}` }),
  selectCategory: (name) => send("/api/fire", { buttonId: `cat:${name}` }),
  setLevel: (strip, level) => send("/api/mixer/set", { id: stripId(strip), level }),
  setAudible: (strip, on) => send("/api/mixer/set", { id: stripId(strip), on }),
  setSwitch: (to, on) =>
    to.type === "replayRecording" ? send("/api/replay/cmd", { cmd: "rec", value: on }) : send("/api/mixer/fn", switchFunction(to, on)),
  setOutput(output, source) {
    const fn = OUTPUT_FUNCTIONS[output];
    const value = { program: "Output", preview: "Preview", multiView: "MultiView", replay: "Replay", mix: "", input: "Input" }[source.type];
    if (source.type === "mix") return send("/api/mixer/fn", { fn, value: `Mix ${source.mix}` });
    return send("/api/mixer/fn", { fn, value, input: source.type === "input" ? source.key : undefined });
  },
  replay: (command) => send("/api/replay/cmd", command),
  ptzHold,
  ptzCommand(camera, command) {
    switch (command.cmd) {
      case "store":
        return send("/api/ptz/cmd", { camera, cmd: "store", value: command.value.number, create: command.value.create });
      case "track":
        return send("/api/ptz/track", { camera, on: command.value ?? "toggle" });
      case "trackedit":
        return send("/api/ptz/track", { camera, ...command.value });
      default:
        return send("/api/ptz/cmd", { camera, ...command });
    }
  },
};
