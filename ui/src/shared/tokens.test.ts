import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";

const css = readFileSync(join(import.meta.dirname, "tokens.css"), "utf8");
const read = (selector: string) => {
  const body = css.slice(css.indexOf(`${selector} {`)).split("\n}")[0]!;
  return Object.fromEntries([...body.matchAll(/--([\w-]+): (#[0-9a-f]{6});/g)].map((m) => [m[1]!, m[2]!]));
};
const dark = read(":root");
const themes = { tối: dark, sáng: { ...dark, ...read(':root[data-theme="light"]') } };

const channels = (hex: string) => [1, 3, 5].map((at) => parseInt(hex.slice(at, at + 2), 16));
const light = (rgb: number[]) => {
  const [r, g, b] = rgb.map((v) => v / 255).map((v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r! + 0.7152 * g! + 0.0722 * b!;
};
const contrast = (a: number[], b: number[]) => {
  const [low, high] = [light(a), light(b)].sort((x, y) => x - y);
  return (high! + 0.05) / (low! + 0.05);
};
const SURFACES = ["bg", "surface", "raised", "button", "field"];

describe.each(Object.entries(themes))("tương phản giao diện %s (WCAG AA)", (_, theme) => {
  const color = (name: string) => channels(theme[name]!);
  /** Giống `color-mix(in srgb, tint share, base)`. */
  const mix = (tint: string, share: number, base: string) => color(tint).map((v, i) => v * share + color(base)[i]! * (1 - share));
  const atLeast = (wanted: number, pairs: [string, number[], number[]][]) => {
    const low = pairs.map(([name, a, b]) => [name, Math.round(contrast(a, b) * 100) / 100] as const).filter(([, value]) => value < wanted);
    expect(low).toEqual([]);
  };

  it("chữ đạt 4,5 trên mọi nền", () => {
    const texts = ["text", "text-secondary", "text-muted", "program-text", "preview-text", "warning"];
    atLeast(4.5, texts.flatMap((text) => [...SURFACES, "surface-hover"].map((back) => [`${text}/${back}`, color(text), color(back)] as [string, number[], number[]])));
  });
  it("chữ trên nút màu đạt 4,5", () => {
    atLeast(4.5, ["accent", "program", "preview"].map((name) => [name, color(`on-${name}`), color(name)]));
  });
  it("chữ trên hàng pha màu đạt 4,5", () => {
    atLeast(4.5, [
      ["chữ mờ/Program", color("text-muted"), mix("program", 0.14, "surface")],
      ["chữ mờ/Preview", color("text-muted"), mix("preview", 0.14, "surface")],
      ["Program/Program", color("program-text"), mix("program", 0.14, "surface")],
      ["Preview/Preview", color("preview-text"), mix("preview", 0.14, "surface")],
      ["cảnh báo/cảnh báo", color("warning"), mix("warning", 0.14, "surface")],
      // Hàng cue đang chạy đổi chữ mờ thành chữ phụ.
      ["chữ phụ/đang chạy", color("text-secondary"), mix("accent", 0.12, "bg")],
    ]);
  });
  it("viền ô nhập, khung tally và vòng tiêu điểm đạt 3", () => {
    atLeast(3, ["edge", "program", "preview", "accent"].flatMap((line) => SURFACES.map((back) => [`${line}/${back}`, color(line), color(back)] as [string, number[], number[]])));
  });
});
