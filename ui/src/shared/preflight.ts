import type { ConnectionView } from "./bindings/ConnectionView";
import type { Cue } from "./bindings/Cue";
import type { Plan } from "./bindings/Plan";
import type { Sending } from "./bindings/Sending";
import { waitsForInput } from "./commands";
import { cueOverlayLabel, overlayWarning } from "./overlays";

export type CheckId = "vmix" | "mock" | "sending" | "inputs" | "lengths" | "overlays" | "awake";

export interface Check {
  id: CheckId;
  /** `null` là chưa biết, vì còn thiếu một mục đứng trước. */
  ok: boolean | null;
  /** Các cue có vấn đề, kèm lý do ngắn nếu có. */
  cues: { id: string; position: number; name: string; why: string }[];
}

/**
 * Kiểm tra trước giờ phát (S18). Chỉ báo, không chặn phát: đạo diễn có thể có lý do riêng.
 * `known` là khóa và số của mọi input vMix đang có, `null` khi chưa nối.
 */
export function preflight(state: {
  connection: ConnectionView;
  sending: Sending;
  plan: Plan;
  known: ReadonlySet<string> | null;
  awake: boolean;
}): Check[] {
  const { connection, sending, plan, known, awake } = state;
  const mock = connection.phase === "mock";
  const connected = connection.phase === "connected";
  const show = plan.overlays.channels;
  const find = (why: (cue: Cue) => string | null) =>
    plan.cues.flatMap((cue, index) => {
      const reason = why(cue);
      return reason === null ? [] : [{ id: cue.id, position: index + 1, name: cue.name, why: reason }];
    });

  const missing = find((cue) =>
    cue.items.some((item) => waitsForInput(item, known)) || cue.overlays.some((overlay) => overlayWarning(overlay, show, known) === "missing") ? "" : null,
  );
  // Cue 0 giây mà không chờ GO thì trôi qua ngay lúc vừa tới.
  const short = find((cue) => (cue.length === 0 && cue.after !== "waitGo" ? "" : null));
  const clash = find((cue) => {
    const bad = cue.overlays.filter((overlay) => ["blocked", "noInput"].includes(overlayWarning(overlay, show, known) ?? ""));
    return bad.length > 0 ? bad.map((overlay) => cueOverlayLabel(overlay, show)).join(", ") : null;
  });
  const cues = (id: CheckId, list: Check["cues"], unknown = false): Check => ({ id, ok: unknown ? null : list.length === 0, cues: list });
  return [
    { id: "vmix", ok: connected, cues: [] },
    { id: "mock", ok: !mock, cues: [] },
    { id: "sending", ok: connected ? sending === "on" : null, cues: [] },
    cues("inputs", missing, known === null),
    cues("lengths", short),
    cues("overlays", clash),
    { id: "awake", ok: awake, cues: [] },
  ];
}
