import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ActionSpec } from "./bindings/ActionSpec";
import type { CameraView } from "./bindings/CameraView";
import type { PtzCamera } from "./bindings/PtzCamera";
import type { PtzMove } from "./bindings/PtzMove";
import { actionLabel, controlLabel, incomplete, modesFor, newAssignment } from "./controls";
import { Hold, mergeCamera, shownPair } from "./ptz";

describe("giữ camera (BR-36)", () => {
  let sent: (PtzMove & { at: number })[];
  let hold: Hold;
  beforeEach(() => {
    vi.useFakeTimers({ now: 0 });
    sent = [];
    hold = new Hold((order) => sent.push({ ...order, at: Date.now() }));
  });
  afterEach(() => vi.useRealTimers());
  const ways = () => sent.map(({ pan, tilt, zoom }) => [pan, tilt, zoom]);

  it("giữ thì nhắc lại đều, thả thì dừng ngay và thôi nhắc", () => {
    hold.set("right", [1, 0, 0, 0]);
    expect(ways()).toEqual([[1, 0, 0]]);
    vi.advanceTimersByTime(1000);
    const gaps = sent.slice(1).map((order, index) => order.at - sent[index]!.at);
    expect(gaps.length).toBeGreaterThanOrEqual(8);
    // Lõi tự dừng sau 400 ms, nên phải nhắc đủ dày để lạc một hai tin cũng không sao.
    expect(Math.max(...gaps)).toBeLessThanOrEqual(130);
    const before = sent.length;
    hold.drop("right");
    expect(sent.length).toBe(before + 1);
    expect(ways().at(-1)).toEqual([0, 0, 0]);
    vi.advanceTimersByTime(1000);
    expect(sent.length).toBe(before + 1);
    expect(sent.map((order) => order.seq)).toEqual(sent.map((_, index) => index + 1));
  });

  it("kéo dồn dập: gửi thưa, giá trị cuối luôn đi, và lệnh dừng không chờ nhịp", () => {
    for (let i = 1; i <= 100; i++) hold.set("stick", [i / 100, 0, 0, 0]);
    expect(sent.length).toBe(1);
    vi.advanceTimersByTime(50);
    expect(ways().at(-1)).toEqual([1, 0, 0]);
    expect(sent.length).toBe(2);
    // Kéo tiếp rồi thả ngay trong cùng một nhịp.
    hold.set("stick", [0.2, 0.9, 0, 0]);
    hold.set("stick", [0, 0, 0, 0]);
    expect(ways().at(-1)).toEqual([0, 0, 0]);
    vi.advanceTimersByTime(500);
    expect(sent.length).toBe(3);
  });

  it("giữ hai nút cùng lúc thì cộng lại, mất focus thì thả hết", () => {
    hold.set("up", [0, 1, 0, 0]);
    hold.set("zoomin", [0, 0, 1, 0]);
    vi.advanceTimersByTime(50);
    expect(ways().at(-1)).toEqual([0, 1, 1]);
    hold.drop("up");
    vi.advanceTimersByTime(50);
    expect(ways().at(-1)).toEqual([0, 0, 1]);
    hold.set("zoomout", [0, 0, -1, 0]);
    expect(ways().at(-1), "hai chiều ngược nhau thì đứng yên").toEqual([0, 0, 0]);
    hold.drop("zoomout");
    hold.dropAll();
    expect(ways().at(-1)).toEqual([0, 0, 0]);
    const count = sent.length;
    hold.dropAll();
    hold.drop("up");
    expect(sent.length, "không giữ gì thì không gửi thừa").toBe(count);
  });
});

it("hai ô không bao giờ hiện cùng một camera", () => {
  const cameras = ["a", "b", "c"].map((id) => ({ id }) as CameraView);
  const pair = (first: string, second: string, list = cameras) => shownPair(list, first, second).map(({ id }) => id);
  expect(pair("", "")).toEqual(["a", "b"]);
  expect(pair("c", "a")).toEqual(["c", "a"]);
  expect(pair("b", "b")).toEqual(["b", "a"]);
  expect(pair("đã xóa", "a")).toEqual(["b", "a"]);
  expect(pair("a", "b", cameras.slice(0, 1))).toEqual(["a"]);
  expect(pair("a", "b", [])).toEqual([]);
});

it("lưu form camera không trả lại những gì vừa đổi ở nơi khác trong lúc form mở", () => {
  const input = (key: string) => ({ key }) as unknown as PtzCamera["tallyInput"];
  const before: PtzCamera = {
    id: "a",
    name: "Cam 1",
    link: { type: "vmix", input: input("k") },
    speed: 50,
    presets: [{ number: 1, name: "Bục", input: null }],
    light: "follow",
    tallyInput: null,
    green: false,
    track: { picture: "", onAir: "gentle", lost: "home", lostPreset: 1 },
  };
  // Trong form: đổi tên camera, tên preset 1, địa chỉ hình.
  const after: PtzCamera = {
    ...before,
    name: "Cam trái",
    presets: [{ number: 1, name: "Bục phát biểu", input: null }],
    track: { ...before.track, picture: "http://127.0.0.1/a.jpg" },
  };
  // Ở máy tính bảng: đổi tốc độ, đèn, cách bám, và STORE hai preset.
  const latest: PtzCamera = {
    ...before,
    speed: 20,
    light: "on",
    presets: [
      { number: 1, name: "Bục", input: input("ảo 1") },
      { number: 3, name: "", input: input("ảo 3") },
    ],
    track: { ...before.track, onAir: "still", lost: "stay" },
  };
  expect(mergeCamera(latest, before, after)).toEqual({
    ...latest,
    name: "Cam trái",
    presets: [
      { number: 1, name: "Bục phát biểu", input: input("ảo 1") },
      { number: 3, name: "", input: input("ảo 3") },
    ],
    track: { picture: "http://127.0.0.1/a.jpg", onAir: "still", lost: "stay", lostPreset: 1 },
  });
  // Chuyển camera từ vMix sang VISCA thì các input ảo cũ phải mất theo.
  const moved = { ...before, link: { type: "visca" } as unknown as PtzCamera["link"], presets: [{ number: 1, name: "Bục", input: null }] };
  expect(mergeCamera(latest, before, moved).presets).toEqual(moved.presets);
});

it("phép gán: nhãn, tham số thiếu, và kiểu núm chỉ hiện khi có nghĩa", () => {
  const preset: ActionSpec = { group: "ptz", name: "preset", kind: "trigger", params: [{ type: "number", min: 1, max: 8, usual: 1 }, { type: "camera" }] };
  const bus: ActionSpec = { group: "audio", name: "bus", kind: "level", params: [{ type: "bus" }] };
  const { action } = newAssignment();
  const own = { ...action, group: "ptz" as const, name: "preset", number: 3, camera: "x" };
  expect(actionLabel(own, preset, [{ id: "x", name: "Cam trái" }])).toBe("Gọi preset · 3 · Cam trái");
  expect(actionLabel(own, preset, [])).toBe("Gọi preset · 3 · Camera đã xóa");
  expect([incomplete({ ...action, group: "audio", name: "bus" }, bus), incomplete(own, preset), incomplete(own, undefined)]).toEqual([true, false, true]);
  const cc = { type: "cc", channel: 1, number: 7 } as const;
  expect(modesFor(cc, bus).length).toBe(4);
  expect(modesFor({ type: "axis", code: 1 }, bus)).toEqual(["absolute"]);
  expect(modesFor(cc, { ...bus, kind: "axis" })).toEqual(["absolute"]);
  expect(controlLabel(cc)).toBe("CC 7 (kênh 1)");
});
