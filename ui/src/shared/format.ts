/** Bỏ dấu và chữ hoa để tìm "san van dong" ra "Sân vận động". */
export function fold(text: string): string {
  return text
    .normalize("NFD")
    .replace(/\p{M}/gu, "")
    .replace(/[đĐ]/g, "d")
    .toLowerCase();
}

/** 184000 → "03:04", 3_661_000 → "01:01:01". */
export function duration(ms: number): string {
  const total = Math.round(ms / 1000);
  const parts = [Math.floor(total / 60) % 60, total % 60];
  const hours = Math.floor(total / 3600);
  if (hours > 0) parts.unshift(hours);
  return parts.map((n) => String(n).padStart(2, "0")).join(":");
}

const clockFormat = new Intl.DateTimeFormat("vi-VN", { timeStyle: "medium", hour12: false });
const minuteFormat = new Intl.DateTimeFormat("vi-VN", { timeStyle: "short", hour12: false });

export const clock = (time: number) => clockFormat.format(time);
export const minute = (time: number) => minuteFormat.format(time);

const stampFormat = new Intl.DateTimeFormat("vi-VN", {
  day: "2-digit",
  month: "2-digit",
  year: "numeric",
  hour: "2-digit",
  minute: "2-digit",
  hour12: false,
});
/** Ngày và giờ của một mốc đã qua. */
export const stamp = (time: number) => stampFormat.format(time);

const two = (n: number) => String(n).padStart(2, "0");

/** Thời lượng cue, đơn vị giây. */
export const length = (seconds: number) => duration(seconds * 1000);

/** Giờ trong ngày của một cue. Quá nửa đêm thì quay về 00:00. */
export function dayClock(seconds: number): string {
  const s = seconds % 86_400;
  return [Math.floor(s / 3600), Math.floor(s / 60) % 60, s % 60].map(two).join(":");
}

/** Cùng quy tắc với `parse_length` của lõi, để hiện ngay kết quả khi đang gõ. */
export function parseLength(text: string): number | null {
  const parts = text
    .trim()
    .replace(/['’′]/g, ":")
    .replace(/["”″:]+$/, "")
    .split(":")
    .map((part) => part.trim());
  if (!parts.every((part) => /^\d{1,6}$/.test(part))) return null;
  const [a = 0, b = 0, c = 0] = parts.map(Number);
  let seconds: number;
  if (parts.length === 1) seconds = a * 60;
  else if (parts.length === 2 && b < 60) seconds = a * 60 + b;
  else if (parts.length === 3 && b < 60 && c < 60) seconds = a * 3600 + b * 60 + c;
  else return null;
  return seconds < 100 * 3600 ? seconds : null;
}

/** Ngày hôm nay dạng `YYYY-MM-DD` theo giờ máy. */
export function today(now = new Date()): string {
  return [now.getFullYear(), two(now.getMonth() + 1), two(now.getDate())].join("-");
}

export const baseName = (path: string) => path.slice(Math.max(path.lastIndexOf("\\"), path.lastIndexOf("/")) + 1);

/** Giờ 24h: `19:30`, `19:30:00` hoặc `19h30`. Luôn hiện kiểu Việt Nam dù Windows cài tiếng Anh. */
export function parseClock(text: string): number | null {
  const match = /^(\d{1,2})(?:[:h.](\d{1,2}))?(?::(\d{1,2}))?$/i.exec(text.trim().replace(/h$/i, ""));
  if (!match) return null;
  const [h = 0, m = 0, s = 0] = match.slice(1).map((part) => Number(part ?? 0));
  return h < 24 && m < 60 && s < 60 ? h * 3600 + m * 60 + s : null;
}

/** `2026-12-28` thành `28/12/2026`. */
export const viDate = (iso: string) => iso.split("-").reverse().join("/");

/** `28/12/2026` thành `2026-12-28`. Ngày không có thật trả về `null`. */
export function parseViDate(text: string): string | null {
  const match = /^(\d{1,2})[/.-](\d{1,2})[/.-](\d{4})$/.exec(text.trim());
  if (!match) return null;
  const [d = 0, m = 0, y = 0] = match.slice(1).map(Number);
  const date = new Date(y, m - 1, d);
  return date.getMonth() === m - 1 && date.getDate() === d ? today(date) : null;
}
