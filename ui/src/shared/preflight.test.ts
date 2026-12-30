import { describe, expect, it } from "vitest";
import type { ConnectionView } from "./bindings/ConnectionView";
import type { Cue } from "./bindings/Cue";
import type { Plan } from "./bindings/Plan";
import type { Sending } from "./bindings/Sending";
import { has } from "./i18n";
import { preflight, type CheckId } from "./preflight";

const input = (number: number) => ({ key: `k${number}`, number, title: `Input ${number}`, kind: "Video" });
const cue = (name: string, change: object = {}) => ({ id: name, name, length: 10, after: "continue", items: [], overlays: [], ...change }) as unknown as Cue;
const cut = (number: number) => ({ id: "c", label: "", type: "vmix", function: "Cut", input: input(number), params: {} });
const plan = (cues: Cue[], channels: object[] = []) => ({ cues, overlays: { auto: true, channels } }) as unknown as Plan;
const KNOWN = new Set(["k1", "1", "k2", "2"]);

const run = (change: { phase?: string; sending?: Sending; plan?: Plan; known?: ReadonlySet<string> | null; awake?: boolean } = {}) => {
  const checks = preflight({
    connection: { phase: change.phase ?? "connected" } as ConnectionView,
    sending: change.sending ?? "on",
    plan: change.plan ?? plan([cue("A", { items: [cut(1)] })]),
    known: change.known === undefined ? KNOWN : change.known,
    awake: change.awake ?? true,
  });
  return { checks, ok: Object.fromEntries(checks.map(({ id, ok }) => [id, ok])) as Record<CheckId, boolean | null> };
};
const names = (id: CheckId, of: Plan) => run({ plan: of }).checks.find((check) => check.id === id)!.cues.map(({ name }) => name);

describe("kiểm tra trước giờ phát", () => {
  it("mọi thứ ổn thì không còn mục nào", () => {
    expect(Object.values(run().ok)).toEqual([true, true, true, true, true, true, true]);
  });
  it("chưa nối thì input và quyền gửi lệnh là chưa biết, không phải đạt", () => {
    expect(run({ phase: "idle", sending: "offline", known: null }).ok).toMatchObject({ vmix: false, mock: true, sending: null, inputs: null });
    expect(run({ phase: "mock", sending: "mock" }).ok).toMatchObject({ vmix: false, mock: false, sending: null, inputs: true });
    expect(run({ sending: "locked" }).ok.sending).toBe(false);
    expect(run({ awake: false }).ok.awake).toBe(false);
  });
  it("nêu đúng cue thiếu input, kể cả overlay", () => {
    const cues = [cue("đủ", { items: [cut(1)] }), cue("thiếu", { items: [cut(9)] }), cue("overlay", { overlays: [{ channel: 1, input: input(8) }] })];
    expect(names("inputs", plan(cues))).toEqual(["thiếu", "overlay"]);
  });
  it("cue 0 giây chờ GO là cố ý, tự đi tiếp hay lặp thì không", () => {
    const cues = [cue("chờ", { length: 0, after: "waitGo" }), cue("trôi", { length: 0 }), cue("lặp", { length: 0, after: "loopUntilGo" })];
    expect(names("lengths", plan(cues))).toEqual(["trôi", "lặp"]);
  });
  it("overlay trùng kênh với overlay chương trình đang giữ, hoặc chưa chọn input", () => {
    const channels = [
      { channel: 1, active: true, mode: "always", input: input(2) },
      { channel: 2, active: true, mode: "yieldToCue", input: input(2) },
    ];
    const cues = [1, 2, 3].map((channel) => cue(`kênh ${channel}`, { overlays: [{ channel, input: channel === 3 ? null : input(1) }] }));
    expect(names("overlays", plan(cues, channels))).toEqual(["kênh 1", "kênh 3"]);
  });
  it("mục nào cũng có đủ câu chữ", () => {
    const ids = run().checks.flatMap(({ id }) => [`preflight-${id}`, `preflight-${id}-bad`, `preflight-${id}-help`]);
    expect(ids.filter((id) => !has(id))).toEqual([]);
  });
});
