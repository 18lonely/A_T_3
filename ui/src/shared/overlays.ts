import type { CueOverlay } from "./bindings/CueOverlay";
import type { Input } from "./bindings/Input";
import type { InputRef } from "./bindings/InputRef";
import type { PlaybackView } from "./bindings/PlaybackView";
import type { ShowOverlay } from "./bindings/ShowOverlay";
import type { ShowOverlays } from "./bindings/ShowOverlays";
import { inputRef } from "./commands";
import { fold } from "./format";
import { t } from "./i18n";
import { kindLabel } from "./inputs";

export const CHANNELS = [1, 2, 3, 4, 5, 6, 7, 8];

export const COLOR_CATEGORIES = ["All", "Red", "Green", "Orange", "Purple", "Aqua", "Blue"];
export const CUSTOM_CATEGORIES = Array.from({ length: 16 }, (_, index) => `Custom${index + 1}`);

export type CategoryLabels = Record<string, string | undefined>;

/** Danh mục Custom chưa đặt nhãn thì hiện `Custom 1`. */
export const categoryLabel = (id: string, labels: CategoryLabels) =>
  labels[id] || (id.startsWith("Custom") ? id.replace("Custom", "Custom ") : t(`category-${id}`));

export const refId = (ref: InputRef) => ref.key || `#${ref.number}`;
const sameInput = (a: InputRef, b: InputRef) => refId(a) === refId(b);

export const refLabel = (ref: InputRef) =>
  ref.title || (ref.number > 0 ? t("input-number", { number: ref.number }) : t("input-unnamed"));

export const isKnown = (ref: InputRef, known: ReadonlySet<string> | null) =>
  known === null || known.has(ref.key || String(ref.number));

/**
 * Các input để chọn: đang có trong vMix, hoặc đã dùng trong kế hoạch khi chưa nối.
 * Input đang chọn mà vMix không còn vẫn hiện, để thấy nó đang trỏ vào đâu.
 */
export function inputOptions(value: InputRef | null, inputs: Input[] | null, used: InputRef[]): InputRef[] {
  const live = inputs?.map(inputRef) ?? [];
  const seen = new Set(live.map(refId));
  const rest = [...(value ? [value] : []), ...(inputs ? [] : used)].filter((ref) => {
    if (seen.has(refId(ref))) return false;
    seen.add(refId(ref));
    return true;
  });
  return [...rest, ...live];
}

/** Tìm theo tên không dấu, loại, hoặc đúng số input. */
export function searchRefs(options: InputRef[], query: string): InputRef[] {
  const words = fold(query).split(/\s+/).filter(Boolean);
  return options.filter((ref) => {
    const text = fold(`${ref.title} ${kindLabel(ref.kind)}`);
    return words.every((word) => text.includes(word) || String(ref.number) === word);
  });
}

/** Kênh gợi ý cho dòng thêm kế tiếp: theo dòng vừa thêm, không thì kênh trống đầu tiên. */
export function extraChannel(overlays: ShowOverlays): number {
  const free = (channel: number) => !overlays.channels.some((o) => o.channel === channel);
  const quiet = (channel: number) => !overlays.channels.some((o) => o.channel === channel && o.active);
  return overlays.extras.at(-1)?.channel ?? CHANNELS.find(free) ?? CHANNELS.findLast(quiet) ?? 8;
}

/** Input sẽ hiện khi cue dùng kênh này, theo BR-24. */
export const cueOverlayInput = (overlay: CueOverlay, show: ShowOverlay[]) =>
  overlay.input ?? show.find((o) => o.channel === overlay.channel)?.input ?? null;

export type OverlayWarning = "blocked" | "noInput" | "missing";

/** Vì sao overlay của cue sẽ không hiện. Cùng quy tắc với `overlay_during` của lõi. */
export function overlayWarning(
  overlay: CueOverlay,
  show: ShowOverlay[],
  known: ReadonlySet<string> | null,
): OverlayWarning | null {
  const input = cueOverlayInput(overlay, show);
  if (!input) return "noInput";
  const shown = show.find((o) => o.channel === overlay.channel);
  if (shown?.active && shown.mode === "always" && !sameInput(shown.input, input)) return "blocked";
  return isKnown(input, known) ? null : "missing";
}

export function cueOverlayLabel(overlay: CueOverlay, show: ShowOverlay[]): string {
  const input = cueOverlayInput(overlay, show);
  const channel = t("cue-overlay", { number: overlay.channel });
  return input ? `${channel}: ${refLabel(input)}` : channel;
}

/** Thay phần gán của một kênh, `null` là bỏ gán. */
export const withChannel = (overlays: ShowOverlays, channel: number, next: ShowOverlay | null): ShowOverlays => ({
  ...overlays,
  channels: [...overlays.channels.filter((o) => o.channel !== channel), ...(next ? [next] : [])],
});

/** Input vMix đang hiện ở từng kênh. */
export const onAirOverlays = (inputs: Input[] | null) =>
  new Map((inputs ?? []).flatMap((input) => input.overlays.map((channel) => [channel, input] as const)));

/** Lõi báo lỗi của overlay tự chuyển chung chỗ với lệnh của cue, dưới mã này. */
export const overlayProblem = (view: PlaybackView, channel: number) => view.problems[`overlay-${channel}`];
