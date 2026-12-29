import type { Input } from "./bindings/Input";
import type { InputGroup } from "./bindings/InputGroup";
import { fold } from "./format";
import { has, t } from "./i18n";

export const GROUPS: InputGroup[] = ["camera", "video", "slides", "graphics", "audio", "other"];

/** Tên loại tiếng Việt. Loại vMix mới chưa có trong bảng thì hiện tên gốc. */
export function kindLabel(kind: string): string {
  return has(`kind-${kind}`) ? t(`kind-${kind}`) : kind;
}

/** Mọi từ trong ô tìm đều phải có mặt. Số input chỉ khớp khi đúng cả số. */
export function filterInputs(inputs: Input[], query: string): Input[] {
  const words = fold(query).split(/\s+/).filter(Boolean);
  return inputs.filter((input) => {
    const text = fold(`${input.title} ${kindLabel(input.kind)} ${input.kind}`);
    return words.every((word) => text.includes(word) || String(input.number) === word);
  });
}

/** Video đặt về đầu được. Cùng quy tắc với `Input::is_clip` của lõi. */
export const isClip = (input: Input) => input.group === "video" && input.durationMs > 0;

/**
 * Thời gian còn lại của clip tính bằng mili giây. `readAt` là lúc lõi đọc vị trí phát.
 * `null` khi không có gì để đếm: nguồn trực tiếp, clip đã hết hoặc chưa phát.
 */
export function remaining(input: Input, readAt: number, now: number): number | null {
  const { durationMs, positionMs, state } = input;
  if (durationMs === 0 || state === "completed") return null;
  if (state === "paused") return positionMs > 0 ? Math.max(0, durationMs - positionMs) : null;
  const at = positionMs + (readAt > 0 ? Math.max(0, now - readAt) : 0);
  return durationMs - (input.looping ? at % durationMs : Math.min(at, durationMs));
}
