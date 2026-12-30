import { useEffect, useRef, useState, type ReactNode } from "react";
import type { ConsoleBackend } from "./backend";
import type { OutputId } from "./bindings/OutputId";
import type { OutputSource } from "./bindings/OutputSource";
import type { OutputState } from "./bindings/OutputState";
import type { Switch } from "./bindings/Switch";
import type { VmixState } from "./bindings/VmixState";
import { t } from "./i18n";
import {
  ExternalIcon,
  FadeToBlackIcon,
  FullscreenIcon,
  MultiCorderIcon,
  RecordIcon,
  StreamIcon,
} from "./icons";

/** Lần bấm thứ hai sớm hơn mức này là bấm đúp, không phải xác nhận. */
const TOO_SOON = 400;
const WAIT = 3000;

/**
 * Nút phải bấm hai lần, cho những việc bấm nhầm là hỏng chương trình: ghi, phát trực tiếp, FTB.
 * Chữ đổi ngay tại chỗ, nút không đổi cỡ. Bấm đúp vẫn chỉ tính là một lần.
 */
export function GuardedButton(props: {
  label: string;
  /** Việc sẽ xảy ra ở lần bấm thứ hai. */
  confirm: string;
  state: string;
  on: boolean;
  /** `live` là đang lên sóng hoặc đang ghi, `warn` là đang che hình. */
  tone: "live" | "warn" | "plain";
  icon?: ReactNode;
  disabled: boolean;
  onPress: () => void;
}) {
  const { label, confirm, state, on, disabled } = props;
  const [armed, setArmed] = useState(false);
  const at = useRef(0);
  useEffect(() => {
    if (!armed) return;
    const timer = setTimeout(() => setArmed(false), WAIT);
    return () => clearTimeout(timer);
  }, [armed]);
  // Trạng thái vừa đổi ở nơi khác thì lần bấm trước không còn ý nghĩa.
  useEffect(() => setArmed(false), [on, disabled]);
  return (
    <button
      type="button"
      className="switch"
      data-tone={props.tone}
      data-on={on}
      data-armed={armed}
      disabled={disabled}
      aria-pressed={on}
      aria-label={armed ? confirm : `${label}: ${state}`}
      title={armed ? confirm : t("switch-help", { action: confirm })}
      onClick={() => {
        const now = performance.now();
        if (!armed) {
          at.current = now;
          return setArmed(true);
        }
        if (now - at.current < TOO_SOON) return;
        setArmed(false);
        props.onPress();
      }}
      // Giữ Enter hoặc phím cách sẽ bấm liên tục.
      onKeyDown={(event) => event.repeat && event.preventDefault()}
    >
      <b>
        {props.icon}
        {label}
      </b>
      <small>{armed ? t("switch-again") : state}</small>
    </button>
  );
}

interface Props {
  backend: ConsoleBackend;
  vmix: VmixState;
  disabled: boolean;
  onError: (error: unknown) => void;
}

/** Hàng nút ghi, phát trực tiếp, External, MultiCorder, Fullscreen, FTB (FR-44). */
export function OutputSwitches({ backend, vmix, disabled, onError }: Props) {
  const button = (id: string, label: string, to: Switch, on: boolean, tone: "live" | "warn" | "plain", icon?: ReactNode) => (
    <GuardedButton
      key={id}
      label={label}
      confirm={t(`output-${to.type}-${on ? "off" : "on"}`, { stream: to.type === "streaming" && to.stream !== null ? to.stream : 0 })}
      state={t(on ? `output-${to.type}-is-on` : "output-is-off")}
      on={on}
      tone={tone}
      icon={icon}
      disabled={disabled}
      onPress={() => void backend.setSwitch(to, !on).catch(onError)}
    />
  );
  const streams = Array.from({ length: Math.max(3, vmix.streams.length) }, (_, index) => index + 1);
  return (
    <section className="switch-groups" aria-label={t("output-title")}>
      <h3>{t("output-group-record")}</h3>
      <div className="switches">
        {button("rec", "REC", { type: "recording" }, vmix.recording, "live", <RecordIcon aria-hidden />)}
        {button("stream", "STREAM", { type: "streaming", stream: null }, vmix.streaming, "live", <StreamIcon aria-hidden />)}
        {button("multi", "MULTICORDER", { type: "multiCorder" }, vmix.multiCorder, "live", <MultiCorderIcon aria-hidden />)}
        {streams.map((stream) =>
          button(`stream-${stream}`, `STREAM ${stream}`, { type: "streaming", stream }, vmix.streams[stream - 1] ?? false, "live"),
        )}
      </div>
      <h3>{t("output-group-screen")}</h3>
      <div className="switches">
        {button("ftb", "FTB", { type: "fadeToBlack" }, vmix.fadeToBlack, "warn", <FadeToBlackIcon aria-hidden />)}
        {button("ext", "EXT", { type: "external" }, vmix.external, "plain", <ExternalIcon aria-hidden />)}
        {button("full", "FULLSCREEN", { type: "fullscreen" }, vmix.fullscreen, "plain", <FullscreenIcon aria-hidden />)}
      </div>
    </section>
  );
}

const OUTPUTS: { id: OutputId; kind: string; number: number }[] = [
  { id: "output2", kind: "output", number: 2 },
  { id: "output3", kind: "output", number: 3 },
  { id: "output4", kind: "output", number: 4 },
  { id: "external2", kind: "external", number: 2 },
  { id: "fullscreen1", kind: "fullscreen", number: 1 },
  { id: "fullscreen2", kind: "fullscreen", number: 2 },
];
const SOURCES = ["program", "preview", "multiView", "replay"] as const;
const VMIX_SOURCES: Record<string, string> = { Output: "program", Preview: "preview", MultiView: "multiView", Replay: "replay" };

/** vMix 30 không ghi External 2 riêng: `SetOutputExternal2` đổi chính `output` số 2. */
export const findOutput = (vmix: VmixState, kind: string, number: number) =>
  vmix.outputs.find((output) => output.kind === kind && output.number === number) ??
  (kind === "external" ? vmix.outputs.find((output) => output.kind === "output" && output.number === number) : undefined);
const shared = (vmix: VmixState, kind: string) => kind === "external" && !vmix.outputs.some((output) => output.kind === kind);

/** Nguồn hiện tại viết thành giá trị của ô chọn, `null` khi vMix không cho biết. */
export function sourceValue(output: OutputState | undefined, vmix: VmixState): string | null {
  if (!output) return null;
  const plain = VMIX_SOURCES[output.source];
  if (plain) return plain;
  if (output.source === "Mix" && output.mix) return `mix:${output.mix}`;
  const input = vmix.inputs.find((i) => i.number === output.input);
  return output.source === "Input" && input ? `input:${input.key}` : null;
}

const parseSource = (value: string): OutputSource => {
  const [type, rest = ""] = [value.split(":")[0]!, value.slice(value.indexOf(":") + 1)];
  if (type === "mix") return { type: "mix", mix: Number(rest) };
  if (type === "input") return { type: "input", key: rest };
  return { type: type as (typeof SOURCES)[number] };
};

/**
 * Chọn nguồn cho từng đầu ra (FR-43). Chọn xong phải bấm *Đổi*, vì phím mũi tên trên ô chọn đổi
 * giá trị ngay, mà đầu ra có thể đang chiếu cho khán giả.
 */
export function OutputSources({ backend, vmix, disabled, onError }: Props) {
  const main = vmix.outputs.find((output) => output.kind === "output" && output.number === 1);
  const tags = main && (["ndi", "omt", "srt"] as const).filter((name) => main[name]);
  return (
    <section className="output-sources" aria-label={t("output-sources")}>
      <div className="output-row">
        <span>Output 1</span>
        <span className="muted" title={t("output-one-help")}>
          {t("output-one")}
          {tags?.map((name) => (
            <span key={name} className="tag">
              {name.toUpperCase()}
            </span>
          ))}
        </span>
      </div>
      {OUTPUTS.map(({ id, kind, number }) => {
        return (
          <SourceRow
            key={id}
            name={t(`output-${id}`)}
            help={shared(vmix, kind) ? t("output-external2-help") : undefined}
            current={sourceValue(findOutput(vmix, kind, number), vmix)}
            vmix={vmix}
            disabled={disabled}
            onApply={(value) => backend.setOutput(id, parseSource(value)).catch(onError)}
          />
        );
      })}
    </section>
  );
}

function SourceRow(props: {
  name: string;
  help?: string;
  current: string | null;
  vmix: VmixState;
  disabled: boolean;
  onApply: (value: string) => Promise<void>;
}) {
  const { name, current, vmix, disabled } = props;
  const [draft, setDraft] = useState<string | null>(null);
  const changed = draft !== null && draft !== current;
  return (
    <form
      className="output-row"
      onSubmit={(event) => {
        event.preventDefault();
        if (changed) void props.onApply(draft).then(() => setDraft(null));
      }}
    >
      <span title={props.help}>{name}</span>
      <select
        aria-label={t("output-source", { name })}
        disabled={disabled}
        value={draft ?? current ?? ""}
        onChange={(event) => setDraft(event.target.value)}
      >
        {current === null && <option value="">{t("output-unknown")}</option>}
        {SOURCES.map((source) => (
          <option key={source} value={source}>
            {t(`source-${source}`)}
          </option>
        ))}
        <optgroup label="Mix">
          {Array.from({ length: 16 }, (_, index) => (
            <option key={index} value={`mix:${index + 1}`}>
              Mix {index + 1}
            </option>
          ))}
        </optgroup>
        <optgroup label="Input">
          {vmix.inputs.map((input) => (
            <option key={input.key} value={`input:${input.key}`}>
              {input.number}. {input.title}
            </option>
          ))}
        </optgroup>
      </select>
      <button className={changed ? "primary" : undefined} disabled={disabled || !changed} aria-label={t("output-apply", { name })}>
        {t("output-change")}
      </button>
    </form>
  );
}
