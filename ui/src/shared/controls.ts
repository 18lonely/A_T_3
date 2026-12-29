import type { Action } from "./bindings/Action";
import type { ActionParam } from "./bindings/ActionParam";
import type { ActionSpec } from "./bindings/ActionSpec";
import type { Assignment } from "./bindings/Assignment";
import type { Control } from "./bindings/Control";
import type { SignalMode } from "./bindings/SignalMode";
import type { SignalRef } from "./bindings/SignalRef";
import { functionLabel } from "./commands";
import { t } from "./i18n";
import { refLabel } from "./overlays";

/** Tên thiết bị ảo trong lõi (`VIRTUAL_DEVICE`). */
export const VIRTUAL = "virtual";
/** Cần ảo phải nhắc lại khi còn giữ, xem `VIRTUAL_LOST` của lõi. */
export const VIRTUAL_KEEP = 120;

export const deviceLabel = (name: string) => (name === VIRTUAL ? t("device-virtual") : name);

/** Mã nút và cần của Windows là số lớn khó đọc, nên chỉ hiện phần cuối. */
export function controlLabel(control: Control): string {
  switch (control.type) {
    case "note":
    case "cc":
    case "program":
      return t(`control-${control.type}`, { number: control.number, channel: control.channel });
    case "pitch":
      return t("control-pitch", { channel: control.channel });
    case "button":
    case "axis":
      return t(`control-${control.type}`, { code: String(control.code & 0xffff) });
  }
}

export const signalLabel = (signal: SignalRef) => `${deviceLabel(signal.device.name)} · ${controlLabel(signal.control)}`;

export const actionName = (action: Pick<Action, "group" | "name">) => t(`do-${action.group}-${action.name}`);

/** `Cut input · Cam 1`. `cameras` để đổi mã camera thành tên. */
export function actionLabel(action: Action, spec: ActionSpec | undefined, cameras: { id: string; name: string }[]): string {
  const has = (type: ActionParam["type"]) => spec?.params.find((param) => param.type === type);
  const number = has("number");
  const parts = [
    actionName(action),
    number?.type === "number" && String(action.number ?? number.usual),
    has("input") && (action.input ? refLabel(action.input) : t("input-choose")),
    has("bus") && (action.bus ? `Bus ${action.bus}` : t("do-bus-choose")),
    has("effect") && functionLabel(action.effect ?? "Cut"),
    has("camera") && action.camera && (cameras.find((camera) => camera.id === action.camera)?.name ?? t("camera-gone")),
  ];
  return parts.filter(Boolean).join(" · ");
}

export const findSpec = (specs: ActionSpec[], action: Pick<Action, "group" | "name">) =>
  specs.find((spec) => spec.group === action.group && spec.name === action.name);

/** Núm xoay vô tận chỉ có nghĩa với CC, và không dùng được cho việc phải thả ra mới dừng. */
export const modesFor = (control: Control | undefined, spec: ActionSpec | undefined): SignalMode[] =>
  control?.type === "cc" && spec && spec.kind !== "hold" && spec.kind !== "axis" ? ["absolute", "twos", "offset", "sign"] : ["absolute"];

export const incomplete = (action: Action, spec: ActionSpec | undefined) =>
  !spec || spec.params.some((param) => (param.type === "input" && !action.input) || (param.type === "bus" && !action.bus));

export const newAssignment = (): Assignment => ({
  id: "",
  enabled: true,
  signal: null,
  action: { group: "plan", name: "go", number: null, input: null, bus: null, effect: null, camera: null },
  mode: "absolute",
  sensitivity: 1,
  invert: false,
});
