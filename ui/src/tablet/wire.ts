import type { ConnectionView } from "../shared/bindings/ConnectionView";
import type { Input } from "../shared/bindings/Input";
import type { Switch } from "../shared/bindings/Switch";
import type { VmixPatch } from "../shared/bindings/VmixPatch";

/** Áp các input vừa đổi lên danh sách cũ. Input không đổi giữ nguyên đối tượng, để khỏi vẽ lại. */
export function applyPatch(old: Input[], { view, inputs, changed }: VmixPatch): ConnectionView {
  if (!view.vmix) return view;
  const fresh = new Map(changed.map((input) => [input.key, input]));
  const list = inputs ?? (fresh.size === 0 ? old : old.map((input) => fresh.get(input.key) ?? input));
  return { ...view, vmix: { ...view.vmix, inputs: list } };
}

export function switchFunction(to: Switch, on: boolean): { fn: string; value?: number } {
  const start = on ? "Start" : "Stop";
  switch (to.type) {
    case "recording":
      return { fn: `${start}Recording` };
    case "streaming":
      // vMix đánh số luồng từ 0.
      return to.stream === null ? { fn: `${start}Streaming` } : { fn: `${start}Streaming`, value: to.stream - 1 };
    case "external":
      return { fn: `${start}External` };
    case "multiCorder":
      return { fn: `${start}MultiCorder` };
    case "fullscreen":
      return { fn: on ? "FullscreenOn" : "FullscreenOff" };
    case "fadeToBlack":
      return { fn: on ? "FadeToBlackOn" : "FadeToBlackOff" };
    case "replayRecording":
      return { fn: "" };
  }
}
