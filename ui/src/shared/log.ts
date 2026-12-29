import type { AirRow } from "./bindings/AirRow";
import type { LogRow } from "./bindings/LogRow";
import { functionLabel } from "./commands";
import { fold, viDate } from "./format";
import { t } from "./i18n";

/** Nội dung một dòng của nhật ký lệnh. Cùng quy tắc với bản CSV của lõi. */
export function logLabel(row: LogRow): string {
  switch (row.event) {
    case "command": {
      const name = row.function && functionLabel(row.function);
      return [name, row.item].filter(Boolean).join(": ") || row.request;
    }
    case "cue":
      return `${t("log-event-cue")} ${row.number}: ${row.name}`;
    case "alarm":
      return row.note ? `${t("alarm-failed")}. ${t(`alarm-${row.note}`)}` : t("log-event-alarm");
    default:
      return t(`log-event-${row.event}`);
  }
}

export const logOutcome = (row: LogRow) => (row.event === "command" ? t(`log-outcome-${row.outcome}`) : "");
export const logSource = (row: LogRow) => ("source" in row && row.source ? t(`log-source-${row.source}`) : "");

/** Mock Mode và khóa vMix là trạng thái chung, không phải lỗi của lệnh. */
export const isProblem = (row: LogRow) =>
  row.event === "command"
    ? !["done", "mock", "locked"].includes(row.outcome)
    : row.event === "alarm" && row.note !== null;

/** Chữ để lọc, đã bỏ dấu. */
export const logText = (row: LogRow) =>
  fold([row.at, logLabel(row), logOutcome(row), logSource(row), row.event === "command" ? `${row.detail ?? ""} ${row.request}` : ""].join(" "));

export const slotLabel = (slot: number) =>
  slot === 0 ? t("tally-program") : slot === 9 ? t("log-slot-ftb") : t("cue-overlay", { number: slot });

export const airText = (row: AirRow) => fold(`${row.from} ${slotLabel(row.slot)} ${row.title} ${row.item}`);

/** `2026-12-28 19:30:05.123` thành mili giây theo giờ máy. */
export const stampTime = (at: string) => new Date(at.replace(" ", "T")).getTime();

/** Giờ của một mốc. Khác ngày đang xem thì kèm ngày. */
export function stampClock(at: string, day: string, millis = false): string {
  const [date = "", time = ""] = at.split(" ");
  const clock = millis ? time : time.slice(0, 8);
  return date === day ? clock : `${viDate(date).slice(0, 5)} ${clock}`;
}

/** Mọi từ đều phải có mặt. */
export function matches(text: string, query: string): boolean {
  return fold(query).split(/\s+/).filter(Boolean).every((word) => text.includes(word));
}
