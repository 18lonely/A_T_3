import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import type { ScoreView } from "./bindings/ScoreView";
import { has } from "./i18n";
import { clockText, inkOn, parseClockText, shownSeconds, tableColumns } from "./score";

/** Các giá trị của một kiểu do Rust sinh ra, để thêm trong lõi mà quên chuỗi thì ở đây báo. */
const values = (type: string) => {
  const source = readFileSync(join(import.meta.dirname, "bindings", `${type}.ts`), "utf8");
  return [...source.slice(source.indexOf("export type")).matchAll(/"(\w+)"/g)].map((found) => found[1]!);
};

describe("bảng tỷ số", () => {
  it("môn, trường, lỗi nào cũng có chuỗi tiếng Việt", () => {
    const specs = readFileSync(join(import.meta.dirname, "../../../crates/score/src/sport.rs"), "utf8");
    const sports = values("Sport");
    expect(sports.length).toBe(28);
    const wanted = [
      ...sports.map((id) => `sport-${id}`),
      ...values("Scoring").map((id) => `score-group-${id}`),
      ...values("ScoreField").map((id) => `score-field-${id}`),
      ...values("ScoreRefused").map((id) => `score-refused-${id}`),
      ...values("TickerProblem").map((id) => `ticker-problem-${id}`),
      ...values("TickerMode").map((id) => `ticker-mode-${id}`),
      ...values("ScoreStyle").map((id) => `score-style-${id}`),
      ...values("Deuce").map((id) => `score-deuce-${id}`),
      ...values("FinalSet").map((id) => `score-final-${id}`),
      ...values("Fouls").filter((id) => id !== "none").map((id) => `score-fouls-${id}`),
      ...values("DeckModel").map((id) => `companion-model-${id}`),
      ...values("DeckPageKind").map((id) => `deck-page-${id}`),
      ...["Knockout", "TechnicalKnockout", "Submission", "Disqualified", "Walkover"].map((id) => `score-by-${id[0]!.toLowerCase()}${id.slice(1)}`),
    ];
    expect(wanted.filter((id) => !has(id))).toEqual([]);
    // Bộ luật đặt sẵn: tên môn đứng ngay trước danh sách `presets` của nó.
    const presets = [...specs.matchAll(/preset\(\s*"(\w+)"/g)].map((found) => found[1]!);
    expect(presets.length).toBeGreaterThan(14);
    const ftl = readFileSync(join(import.meta.dirname, "vi.ftl"), "utf8");
    expect(presets.filter((id) => !new RegExp(`^score-preset-\\w+-${id} =`, "m").test(ftl))).toEqual([]);
  });

  it("đồng hồ đọc như lõi: đếm xuống thì còn 0,4 giây vẫn là 1", () => {
    const clock = (shownMs: number, down: boolean, running = true) => ({ shownMs, down, running });
    expect(shownSeconds(clock(5000, true), 4600)).toBe(1);
    expect(shownSeconds(clock(5000, true), 5000)).toBe(0);
    expect(shownSeconds(clock(5000, true), 9000)).toBe(0);
    expect(shownSeconds(clock(5000, false), 999)).toBe(5);
    expect(shownSeconds(clock(5000, false), 1000)).toBe(6);
    expect(shownSeconds(clock(5000, true, false), 4000)).toBe(5);
    expect([0, 65, 5999, 6000].map(clockText)).toEqual(["00:00", "01:05", "99:59", "100:00"]);
    expect(["12:05", "45", "0:07", "7'30", "1:60", "", "abc", "1:2:3"].map(parseClockText)).toEqual([725, 2700, 7, 450, null, null, null, null]);
  });

  it("chữ trên màu đội luôn đọc được", () => {
    const light = (hex: string) => {
      const part = [1, 3, 5].map((at) => parseInt(hex.slice(at, at + 2), 16) / 255).map((v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
      return 0.2126 * part[0]! + 0.7152 * part[1]! + 0.0722 * part[2]!;
    };
    for (let n = 0; n < 4096; n += 7) {
      const color = `#${[n >> 8, (n >> 4) & 15, n & 15].map((v) => v.toString(16).repeat(2)).join("")}`;
      const [a, b] = [light(color), light(inkOn(color))].sort((x, y) => y - x);
      expect((a! + 0.05) / (b! + 0.05), color).toBeGreaterThanOrEqual(4.5);
    }
  });

  it("bảng chi tiết chia đúng hiệp, set và tiebreak", () => {
    const view = (part: object, game: object) =>
      ({ rules: { periods: 4 }, game: { score: [0, 0], games: [0, 0], parts: [], period: 1, between: false, over: null, count: { half: "top" }, ...game }, ...part }) as unknown as ScoreView;
    const read = (v: ScoreView) => tableColumns(v).map(({ values, live }) => `${values.join("-")}${live ? "*" : ""}`);
    const part = (a: number, b: number, tiebreak: [number, number] | null = null) => ({ points: [a, b], tiebreak });
    expect(read(view({ scoring: "points", sport: "basketball" }, { score: [30, 28], period: 2, parts: [part(20, 15)] }))).toEqual(["20-15", "10-13*"]);
    expect(read(view({ scoring: "sets", sport: "volleyball" }, { score: [25, 20], period: 1, parts: [part(25, 20)], between: true }))).toEqual(["25-20"]);
    expect(read(view({ scoring: "tennis", sport: "tennis" }, { games: [2, 1], period: 2, parts: [part(7, 6, [7, 4])] }))).toEqual(["7-6 (4)", "2-1*"]);
    // Cuối inning 1: lượt của đội khách đã nằm trong cột, đội nhà đang đánh.
    expect(read(view({ scoring: "goals", sport: "baseball" }, { score: [2, 1], parts: [part(0, 1)], count: { half: "bottom" } }))).toEqual(["2-1*"]);
  });
});
