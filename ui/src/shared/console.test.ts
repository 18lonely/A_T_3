import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import type { ConnectionView } from "./bindings/ConnectionView";
import type { Input } from "./bindings/Input";
import type { VmixState } from "./bindings/VmixState";
import { decibels } from "./Fader";
import { findOutput, sourceValue } from "./Outputs";
import { cameraName, hasDesk, NO_REPLAY_SETUP, timecode } from "./replay";
import { quickSeconds } from "./ReplayDesk";
import { functionLabel } from "./commands";
import { has } from "./i18n";
import { mixerModel } from "./strips";
import { applyPatch, switchFunction } from "../tablet/wire";

const input = (number: number, title: string, volume: number | null, change: Partial<Input> = {}): Input => ({
  key: `k${number}`,
  number,
  title,
  kind: "Video",
  group: "video",
  state: "paused",
  durationMs: 0,
  positionMs: 0,
  looping: false,
  muted: volume === null ? null : false,
  volume,
  tally: "off",
  overlays: [],
  items: [],
  selected: null,
  fields: [],
  ...change,
});
const inputs = [input(1, "Micro dẫn", 80), input(2, "Khách mời", 40), input(3, "Logo", null), input(4, "Nhạc nền", 0)];
const vmix = { version: "30.0.0.1", inputs, buses: [{ bus: "M", volume: 100, muted: false }], outputs: [] } as unknown as VmixState;
const ref = (number: number) => ({ key: `k${number}`, number, title: "", kind: "" });

describe("mixer", () => {
  const groups = [{ id: "g", name: "Nói", members: [ref(1), ref(2), ref(3), ref(9)] }];
  it("ghim lên đầu, nhóm lấy mức to nhất và đếm người có tiếng", () => {
    const setup = { groups, pins: ["group:g", "input:k9", "input:k2"], fadeMs: 300 };
    const model = mixerModel(vmix, { off: ["input:k2"], problem: null }, setup);
    expect(model.pinned.map((strip) => strip.name)).toEqual(["Nói", "Khách mời"]);
    expect(model.inputs.map((strip) => strip.name)).toEqual(["Micro dẫn", "Nhạc nền"]);
    const group = model.pinned[0]!;
    expect([group.level, group.off, group.group?.heard.length, group.group?.missing]).toEqual([80, false, 2, 2]);
    expect(group.meters).toEqual(["input:k1", "input:k2"]);
    const quiet = mixerModel(vmix, { off: ["input:k1", "input:k2"], problem: null }, setup);
    expect(quiet.pinned[0]!.off).toBe(true);
  });
  it("tìm không dấu, thấy cả dải đã ghim", () => {
    const setup = { groups, pins: ["input:k2"], fadeMs: 300 };
    const found = mixerModel(vmix, { off: [], problem: null }, setup, "khach");
    expect([found.pinned.length, found.inputs.map((strip) => strip.number)]).toEqual([0, [2]]);
  });
  it("đổi vị trí fader ra dB như vMix", () => {
    expect([100, 50, 0].map(decibels)).toEqual(["0", "−24", "−∞"]);
    expect(decibels(76)).toBe("−9,5");
    expect(decibels(97)).toBe("−1,1");
  });
});

describe("đầu ra", () => {
  const output = { kind: "output", number: 2, source: "Output", mix: 0, input: null, ndi: false, omt: false, srt: false };
  it("đọc nguồn đang dùng", () => {
    expect(sourceValue(output, vmix)).toBe("program");
    expect(sourceValue({ ...output, source: "Mix", mix: 3 }, vmix)).toBe("mix:3");
    expect(sourceValue({ ...output, source: "Input", input: 2 }, vmix)).toBe("input:k2");
    expect(sourceValue({ ...output, source: "Lạ" }, vmix)).toBeNull();
    expect(sourceValue(undefined, vmix)).toBeNull();
  });
  it("vMix 30 không ghi External 2 riêng, nguồn của nó là Output 2", () => {
    const real = { ...vmix, outputs: [output, { ...output, kind: "fullscreen", source: "Preview" }] } as VmixState;
    expect(findOutput(real, "external", 2)).toBe(output);
    const own = { ...output, kind: "external" };
    expect(findOutput({ ...real, outputs: [output, own] }, "external", 2)).toBe(own);
    expect(findOutput(real, "output", 3)).toBeUndefined();
  });
  it("tên hàm gửi từ máy tính bảng, luồng tính từ 0", () => {
    expect(switchFunction({ type: "streaming", stream: 2 }, true)).toEqual({ fn: "StartStreaming", value: 1 });
    expect(switchFunction({ type: "streaming", stream: null }, false)).toEqual({ fn: "StopStreaming" });
    expect(switchFunction({ type: "fadeToBlack" }, true)).toEqual({ fn: "FadeToBlackOn" });
  });
});

describe("replay", () => {
  it("phím theo bộ thời gian, bàn replay cần vMix 30", () => {
    const setup = { ...NO_REPLAY_SETUP, times: "long" as const, names: { "2": "Khung thành" } };
    expect(["Comma", "Period", "Slash", "KeyA"].map((code) => quickSeconds(code, setup))).toEqual([10, 20, 30, null]);
    expect([cameraName(setup, 1), cameraName(setup, 2)]).toEqual(["Camera 1", "Khung thành"]);
    expect(["29.0.0.48", "30.0.0.1", "31.1", ""].map((version) => hasDesk({ ...vmix, version }))).toEqual([false, true, true, false]);
    expect([timecode("2026-12-28T19:30:05.120"), timecode("")]).toEqual(["19:30:05.12", "--:--:--.--"]);
    expect(functionLabel("ReplayACamera12")).toBe("Chọn góc replay 12");
  });
});

describe("máy tính bảng", () => {
  it("áp phần vừa đổi, input không đổi giữ nguyên đối tượng", () => {
    const view = { phase: "connected", vmix: { ...vmix, inputs: [] } } as unknown as ConnectionView;
    const first = applyPatch([], { view, inputs, changed: [] }).vmix!.inputs;
    expect(first).toEqual(inputs);
    const next = applyPatch(first, { view, inputs: null, changed: [input(2, "Khách mời", 55)] }).vmix!.inputs;
    expect(next.map((i) => i.volume)).toEqual([80, 55, null, 0]);
    expect(next[0]).toBe(first[0]);
    expect(applyPatch(next, { view, inputs: null, changed: [] }).vmix!.inputs).toBe(next);
    expect(applyPatch(next, { view: { ...view, vmix: null }, inputs: null, changed: [] }).vmix).toBeNull();
  });
});

it("mọi mã chuỗi viết thẳng trong mã đều có câu tiếng Việt", () => {
  const files = (folder: string): string[] =>
    readdirSync(folder).flatMap((name) => {
      const path = join(folder, name);
      if (statSync(path).isDirectory()) return name === "bindings" ? [] : files(path);
      return /(?<!\.test)\.tsx?$/.test(name) ? [path] : [];
    });
  const source = files(join(import.meta.dirname, "..")).map((path) => readFileSync(path, "utf8")).join("\n");
  const ids = [...source.matchAll(/\bt\(\s*"([\w-]+)"/g)].map((match) => match[1]!);
  expect(ids.length).toBeGreaterThan(300);
  expect([...new Set(ids)].filter((id) => !has(id))).toEqual([]);
});
