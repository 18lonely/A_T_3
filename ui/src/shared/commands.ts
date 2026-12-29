import type { Bus } from "./bindings/Bus";
import type { Cue } from "./bindings/Cue";
import type { CueItem } from "./bindings/CueItem";
import type { FunctionSpec } from "./bindings/FunctionSpec";
import type { Input } from "./bindings/Input";
import type { InputRef } from "./bindings/InputRef";
import type { ItemBody } from "./bindings/ItemBody";
import type { ParamKind } from "./bindings/ParamKind";
import type { ShowInfo } from "./bindings/ShowInfo";
import { has, t } from "./i18n";

export const BUSES: Bus[] = ["M", "A", "B", "C", "D", "E", "F", "G"];

export type VmixBody = Extract<ItemBody, { type: "vmix" }>;

/** Danh mục hàm do lõi cung cấp, nạp một lần khi mở app. */
let catalog: FunctionSpec[] = [];
export const setCatalog = (list: FunctionSpec[]) => {
  catalog = list;
};
export const allFunctions = () => catalog;
export const findFunction = (name: string) => catalog.find((f) => f.name === name);

/** Hàm lạ từ file cũ hiện đúng tên gốc. */
export function functionLabel(name: string): string {
  const camera = /^Replay[A-D]?Camera(\d+)$/.exec(name)?.[1];
  if (camera) return t("fn-ReplayCamera", { number: camera });
  const [, prefix, number, suffix] = /^(OverlayInput|Stinger)(\d)(\w*)$/.exec(name) ?? [];
  const id = prefix ? `fn-${prefix.replace("Input", "")}${suffix}` : `fn-${name}`;
  return has(id) ? t(id, { number: number ?? "" }) : name;
}

/** Chữ trên nút lệnh. Cùng quy tắc với `item_label` trong bản xuất. */
export function itemLabel(item: CueItem): string {
  switch (item.type) {
    case "vmix": {
      const target = item.label || (item.input && (item.input.title || t("input-number", { number: item.input.number })));
      return target ? `${functionLabel(item.function)}: ${target}` : functionLabel(item.function);
    }
    case "http":
      return `${t("fn-http")}: ${item.label || item.url}`;
    case "text":
      return item.label;
    case "lineBreak":
      return t("fn-lineBreak");
  }
}

export const inputRef = (input: Input): InputRef => ({
  key: input.key,
  number: input.number,
  title: input.title,
  kind: input.kind,
});

/** Chỉ dùng số khi lệnh không có khóa, vì số đổi theo thứ tự trong vMix. */
export const findInput = (inputs: Input[], ref: InputRef) =>
  inputs.find((i) => (ref.key ? i.key === ref.key : i.number === ref.number));

export const isMissing = (item: CueItem, inputs: Input[] | null) =>
  inputs !== null && item.type === "vmix" && item.input !== null && !findInput(inputs, item.input);

/** Giống `isMissing`, nhưng tra trong tập khóa và số dựng sẵn để duyệt cả kế hoạch cho nhanh. */
export const waitsForInput = (item: CueItem, known: ReadonlySet<string> | null) =>
  known !== null &&
  item.type === "vmix" &&
  item.input !== null &&
  !known.has(item.input.key || String(item.input.number));

const DEFAULTS: Partial<Record<ParamKind, string>> = {
  duration: "1000",
  volume: "100",
  volumeFade: "100,500",
  bus: "A",
  color: "#FFFFFF",
  timespan: "00:05:00",
  seconds: "30",
  index: "1",
  category: "All",
  effect: "Cut",
};

/** Tham số vMix mà từng loại ô nhập ghi vào. */
export const paramKey = (kind: ParamKind) =>
  kind === "duration" ? "Duration" : kind === "fieldName" ? "SelectedName" : kind === "effect" ? "Transition" : "Value";

export function defaultParams(name: string): Record<string, string> {
  const params: Record<string, string> = {};
  for (const kind of findFunction(name)?.params ?? []) params[paramKey(kind)] = DEFAULTS[kind] ?? "";
  return params;
}

export function paramValid(kind: ParamKind, value: string): boolean {
  const within = (text: string, min: number, max: number) =>
    /^\d+$/.test(text) && Number(text) >= min && Number(text) <= max;
  switch (kind) {
    case "duration":
      return within(value, 0, 10_000);
    case "volume":
      return within(value, 0, 100);
    case "volumeFade": {
      const [volume = "", ms = "", ...rest] = value.split(",");
      return rest.length === 0 && within(volume, 0, 100) && within(ms, 0, 60_000);
    }
    case "bus":
      return /^[MA-G]$/.test(value);
    case "stream":
      return value === "" || within(value, 0, 9);
    case "color":
      return /^#([\da-f]{6}|[\da-f]{8})$/i.test(value);
    case "timespan":
      return /^\d{2}:[0-5]\d:[0-5]\d$/.test(value);
    case "seconds":
      return /^-?\d+$/.test(value);
    case "index":
      return within(value, 1, 10_000);
    case "playlistName":
    case "category":
      return value.trim() !== "";
    case "effect":
      return effects().includes(value);
    case "fieldName":
    case "text":
    case "filePath":
      return true;
  }
}

/** Video có độ dài thì giữ hết video. Camera và ảnh để trống, lõi lấy thời lượng mặc định. */
export const holdFor = (input: Input) => (input.durationMs >= 1000 ? input.durationMs : null);

/** Mục mà `SelectIndex` sẽ chọn trong Video List, nếu vMix đang có danh sách đó. */
export const chosenItem = (input: Input, params: Record<string, string | undefined>) =>
  input.items[Number(params.Value) - 1];

/** Lệnh giữ hình trong bao lâu. Lệnh chọn mục thì theo mục đó, không theo mục đang chọn trong vMix. */
export function holdOf(name: string, input: Input, params: Record<string, string | undefined>): number | null {
  if (!putsOnAir(name)) return null;
  if (name !== "SelectIndex" || input.items.length === 0) return holdFor(input);
  return chosenItem(input, params)?.durationMs ?? null;
}

export function newCommand(name: string, input: Input | null): CueItem {
  const params = defaultParams(name);
  return {
    id: "",
    label: "",
    type: "vmix",
    function: name,
    input: input && inputRef(input),
    params,
    holdMs: input && holdOf(name, input, params),
    asText: false,
    noFade: false,
    noBus: false,
  };
}

/** Lệnh từ phím tắt và nút trên input: gửi đúng lệnh đó, không kèm việc về tiếng của kế hoạch. */
export const plainCommand = (name: string, input: Input | null) =>
  ({ ...newCommand(name, input), noFade: true, noBus: true }) as CueItem;

/** Lệnh tạo khi thả một input vào cue. Nguồn chỉ có tiếng thì bật tiếng, không cắt hình. */
export const droppedCommand = (input: Input, effect: string) =>
  newCommand(input.group === "audio" ? "AudioOn" : effect, input);

/** Lệnh tạo khi thả một mục của Video List vào cue (FR-23). `number` tính từ 1. */
export function droppedItem(input: Input, number: number, effect: string): CueItem {
  const params = { Value: String(number), Transition: effect };
  const label = (input.items[number - 1]?.name ?? "").slice(0, 100);
  return { ...newCommand("SelectIndex", input), label, params, holdMs: holdOf("SelectIndex", input, params) } as CueItem;
}

const SET = ["PreviewInput", "Cut", "Restart", "NextItem", "PreviousItem", "Play", "Pause"];
export const commandSet = (input: Input) => SET.map((name) => newCommand(name, input));

/** Lệnh có được fade âm lượng và định tuyến bus khi lên hình. Cùng quy tắc với `takes_the_air` của lõi. */
export function carriesSound(body: VmixBody): boolean {
  const effect = body.params.Transition;
  if (body.function === "SelectIndex") return Boolean(effect) && putsOnAir(effect!);
  if (body.function === "SelectVideoList") return putsOnAir(effect || "Cut");
  return putsOnAir(body.function);
}

/** Các kiểu đưa hình lên cho lệnh chọn mục và khi kéo input. */
export const effects = () =>
  allFunctions()
    .filter((f) => f.group === "transition" || f.name === "PreviewInput")
    .map((f) => f.name);

/** Dòng lệnh vMix sẽ nhận, để người dựng kiểm tra trước. Fade viết theo trường hợp input chưa lên sóng. */
export function preview(body: VmixBody, sound: Pick<ShowInfo, "fade" | "buses"> | null = null): string {
  const call = (name: string, params: [string, string][] = []) => {
    const parts = [`Function=${name}`];
    if (body.input) parts.push(`Input=${body.input.key || body.input.number}`);
    return [...parts, ...params.map(([key, value]) => `${key}=${value}`)].join("&");
  };
  const { Transition: effect, ...rest } = body.params;
  const take = (text: string) => {
    if (!sound || !carriesSound(body)) return text;
    const steps = [text];
    const { on, ms, level } = sound.fade;
    if (on && !body.noFade) {
      steps.unshift(call("SetVolume", [["Value", "0"]]));
      steps.push(ms > 0 ? call("SetVolumeFade", [["Value", `${level},${ms}`]]) : call("SetVolume", [["Value", String(level)]]));
    }
    if (body.input && !body.noBus) steps.push(...sound.buses.map((bus) => call("AudioBusOn", [["Value", bus]])));
    return steps.join(" → ");
  };
  // Lệnh riêng của app, vMix chỉ nhận lệnh chuyển cảnh.
  if (body.function === "SelectVideoList") return take(call(effect || "Cut"));
  const first = call(body.function, Object.entries(rest).filter(([, value]) => value !== "") as [string, string][]);
  return body.function === "SelectIndex" && effect ? `${first} → ${take(call(effect))}` : take(first);
}

export const emptyCue = (name: string): Cue => ({
  id: "",
  name,
  length: 300,
  color: null,
  segment: "",
  location: "",
  media: "",
  recording: "",
  notes: "",
  technicalNotes: "",
  after: "continue",
  items: [],
  overlays: [],
});

/** Tổng thời lượng các lệnh chuyển cảnh, cùng quy tắc với `commands_length` của lõi (BR-06). */
export function holdSeconds(items: CueItem[], stillSeconds: number): number | null {
  let total: number | null = null;
  for (const item of items) {
    if (item.type === "vmix" && putsOnAir(item.function)) {
      total = (total ?? 0) + (item.holdMs ?? stillSeconds * 1000);
    }
  }
  return total === null ? null : Math.ceil(total / 1000);
}

/** Lệnh đưa một hình lên Program, nên được tính vào thời lượng cue. */
export const putsOnAir = (name: string) =>
  findFunction(name)?.group === "transition" ||
  ["ActiveInput", "QuickPlay", "SelectIndex", "SelectVideoList"].includes(name);
