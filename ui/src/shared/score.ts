import { useEffect, useRef, useState } from "react";
import type { ClockView } from "./bindings/ClockView";
import type { Problem } from "./bindings/Problem";
import type { ScoreEdit } from "./bindings/ScoreEdit";
import type { ScoreOrder } from "./bindings/ScoreOrder";
import type { ScoreSide } from "./bindings/ScoreSide";
import type { ScoreView } from "./bindings/ScoreView";
import type { SportSpec } from "./bindings/SportSpec";
import type { TickerOrder } from "./bindings/TickerOrder";
import type { TickerTitle } from "./bindings/TickerTitle";
import type { TitleEdit } from "./bindings/TitleEdit";
import { has, t } from "./i18n";

export const SIDES = ["home", "away"] as const satisfies readonly ScoreSide[];

/** Phần tỷ số và ticker, có đủ ở cả app và máy tính bảng. */
export interface ScoreBackend {
  sports(): Promise<SportSpec[]>;
  /** Ném `{ score: ScoreRefused }` khi luật không cho, hoặc `Problem`. */
  scoreOrder(order: ScoreOrder): Promise<void>;
  scoreEdit(edit: ScoreEdit): Promise<void>;
  /** Ném `Problem`. */
  titleEdit(edit: TitleEdit): Promise<void>;
  resendTitles(): Promise<void>;
  tickerOrder(order: TickerOrder): Promise<void>;
  setTickerTitle(title: TickerTitle | null): Promise<void>;
  /** `logo` là mã của ảnh, đổi khi ảnh đổi. */
  logoUrl(side: ScoreSide, logo: string): string;
  /** Chọn file ảnh, chỉ có trên máy tính. Trả `false` nếu ảnh không dùng được, `null` nếu hủy. */
  pickLogo?(side: ScoreSide): Promise<boolean | null>;
}

/** Lời giải thích cho mọi kiểu lỗi mà bảng tỷ số và ticker trả về. */
export function scoreError(error: unknown): string {
  if (typeof error === "string") {
    for (const kind of ["score-refused", "ticker-problem"]) if (has(`${kind}-${error}`)) return t(`${kind}-${error}`);
    return t("tablet-refused");
  }
  const { outcome, detail } = error as Problem;
  return [t(`outcome-${outcome}`), detail].filter(Boolean).join(" ");
}

/** Số giây như trên bảng: đếm xuống thì còn 0,4 giây vẫn là 1. Cùng quy tắc với `Clock::seconds`. */
export function shownSeconds(clock: ClockView, passed: number): number {
  const moved = clock.running ? passed : 0;
  const ms = Math.max(0, clock.down ? clock.shownMs - moved : clock.shownMs + moved);
  return clock.down ? Math.ceil(ms / 1000) : Math.floor(ms / 1000);
}

export const clockText = (seconds: number) =>
  `${String(Math.floor(seconds / 60)).padStart(2, "0")}:${String(seconds % 60).padStart(2, "0")}`;

/** `12:05`, `725`, `0:07`. Số trần là phút, như ô thời lượng của cue. */
export function parseClockText(text: string): number | null {
  const found = /^\s*(\d{1,3})(?:\s*[:'.]\s*(\d{1,2}))?\s*$/.exec(text);
  if (!found) return null;
  const seconds = Number(found[2] ?? 0);
  return seconds < 60 ? Number(found[1]) * 60 + seconds : null;
}

/** Đồng hồ tự đếm tiếp từ lần cuối lõi báo về. */
export function useClock(clock: ClockView | null): number {
  const anchor = useRef({ clock, at: performance.now() });
  if (anchor.current.clock !== clock) anchor.current = { clock, at: performance.now() };
  const read = () => (clock ? shownSeconds(clock, performance.now() - anchor.current.at) : 0);
  const [, draw] = useState(0);
  const running = clock?.running ?? false;
  const last = useRef(0);
  useEffect(() => {
    if (!running) return;
    const timer = setInterval(() => {
      const now = read();
      if (now !== last.current) draw((n) => n + 1);
    }, 50);
    return () => clearInterval(timer);
  });
  return (last.current = read());
}

/** Màu chữ đọc được trên một nền màu bất kỳ. */
export function inkOn(color: string): "#000000" | "#ffffff" {
  const part = (at: number) => {
    const value = parseInt(color.slice(at, at + 2), 16) / 255;
    return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
  };
  const light = 0.2126 * part(1) + 0.7152 * part(3) + 0.0722 * part(5);
  // So tương phản WCAG với trắng và với đen, lấy bên cao hơn: luôn đạt ít nhất 4,5.
  return 1.05 / (light + 0.05) >= (light + 0.05) / 0.05 ? "#ffffff" : "#000000";
}

/** Môn này đếm bằng set, nên số lớn trên bảng là điểm của set đang đánh. */
export const bySets = ({ scoring }: ScoreView) => scoring === "sets" || scoring === "tennis" || scoring === "darts";

/** Các cột nhỏ cạnh điểm chính: set, rồi game hoặc leg. */
export function subScores(view: ScoreView): { id: "sets" | "games" | "legs"; values: [number, number] }[] {
  const { scoring, game } = view;
  if (scoring === "sets") return [{ id: "sets", values: game.sets }];
  if (scoring === "tennis") return [{ id: "sets", values: game.sets }, { id: "games", values: game.games }];
  if (scoring === "darts") return [{ id: "sets", values: game.sets }, { id: "legs", values: game.games }];
  return [];
}

/** Các cột của bảng chi tiết. Phần đang đấu đứng cuối, trừ khi nó vừa được ghi vào `parts`. */
export function tableColumns(view: ScoreView): { label: string; values: [string, string]; live: boolean }[] {
  const { game, rules, scoring } = view;
  const columns = game.parts.map(({ points, tiebreak }, index) => ({
    label: String(index + 1),
    values: points.map((value, side) => (tiebreak && value < points[1 - side]! ? `${value} (${tiebreak[side]})` : String(value))) as [string, string],
    live: false,
  }));
  const finished = game.over !== null || game.between;
  if (finished && !(scoring === "goals" && rules.periods === 0)) return columns;
  if (scoring === "sets") columns.push({ label: String(game.period), values: game.score.map(String) as [string, string], live: true });
  else if (scoring === "tennis" || (scoring === "darts" && !game.between)) columns.push({ label: String(game.period), values: game.games.map(String) as [string, string], live: true });
  else if ((scoring === "goals" || scoring === "points") && rules.periods > 0) {
    const before = [0, 1].map((side) => game.parts.reduce((sum, { points }) => sum + points[side]!, 0));
    // Ở cuối inning, lượt của đội khách đã nằm sẵn trong cột cuối.
    const half = view.sport === "baseball" || view.sport === "softball" ? game.count.half : "top";
    const own = game.score.map((value, side) => Math.max(0, value - before[side]!));
    if (half === "bottom" && columns.length > 0) {
      const last = columns[columns.length - 1]!;
      last.values = [String(Number(last.values[0]) + own[0]!), last.values[1]];
      last.live = true;
    } else columns.push({ label: String(game.period), values: own.map(String) as [string, string], live: true });
  }
  return columns;
}

export const mainScore = (view: ScoreView): [string, string] =>
  bySets(view) ? (view.game.sets.map(String) as [string, string]) : view.points;
