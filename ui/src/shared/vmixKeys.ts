import type { CueItem } from "./bindings/CueItem";
import type { Input } from "./bindings/Input";
import { plainCommand as plain } from "./commands";

/** Input vMix hiểu riêng: 0 là input ở Preview, -1 là input ở Program. */
const PREVIEW = "0";
const PROGRAM = "-1";

const TRANSPORT: Record<string, string> = {
  Space: "PlayPause",
  KeyR: "Restart",
  KeyN: "NextItem",
  KeyB: "PreviousItem",
  KeyL: "Loop",
};

/** Bảng tham chiếu (mục 16.6 của tài liệu BA). Mỗi dòng có chuỗi `keys-{id}`. */
export const VMIX_KEYS = [
  { id: "preview", keys: ["1", "…", "9", "0"] },
  { id: "cut-input", keys: ["F1", "…", "F10"] },
  { id: "cut", keys: ["C", "Ctrl+Enter"] },
  { id: "play", keys: ["Space"] },
  { id: "restart", keys: ["R"] },
  { id: "next", keys: ["N"] },
  { id: "previous", keys: ["B"] },
  { id: "loop", keys: ["L"] },
  { id: "overlay", keys: ["Ctrl+Shift+1", "…", "8"] },
  { id: "replay", keys: [",", ".", "/"] },
  { id: "replay-stop", keys: ["Esc"] },
] as const;

type Press = Pick<KeyboardEvent, "code" | "shiftKey" | "ctrlKey">;

/** F1–F10 có nghĩa riêng trong WebView, ví dụ F5 tải lại trang, nên luôn phải chặn. */
export const isFunctionKey = (event: Press) => /^F([1-9]|10)$/.test(event.code) && !event.shiftKey && !event.ctrlKey;

/**
 * Lệnh vMix của một phím, theo phím vật lý để bộ gõ tiếng Việt không làm sai.
 * Trả về số input nếu vMix không có input đó, `null` nếu không phải phím tắt vMix.
 */
export function vmixKey(event: Press, inputs: Input[]): CueItem | number | null {
  const { code, shiftKey, ctrlKey } = event;
  if (code === "KeyC" && !shiftKey && !ctrlKey) return plain("Cut", null);
  if (code === "Enter" && !shiftKey && ctrlKey) return plain("Cut", null);
  if (ctrlKey) return null;

  const transport = TRANSPORT[code];
  if (transport) {
    return { ...plain(transport, null), params: { Input: shiftKey ? PROGRAM : PREVIEW } } as CueItem;
  }
  if (shiftKey) return null;
  const [, key, digit] = /^(F|Digit)(\d+)$/.exec(code) ?? [];
  if (!key || (key === "F" && !isFunctionKey(event))) return null;
  const number = Number(digit) || 10;
  const input = inputs.find((i) => i.number === number);
  return input ? plain(key === "F" ? "Cut" : "PreviewInput", input) : number;
}
