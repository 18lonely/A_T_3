import { useEffect, useState } from "react";
import type { PlanBackend } from "../shared/backend";
import type { Input } from "../shared/bindings/Input";
import type { Problem } from "../shared/bindings/Problem";
import type { TallyProtocol } from "../shared/bindings/TallyProtocol";
import type { TallyRule } from "../shared/bindings/TallyRule";
import type { TallyRuleState } from "../shared/bindings/TallyRuleState";
import type { TallyView } from "../shared/bindings/TallyView";
import type { TallyWhen } from "../shared/bindings/TallyWhen";
import { t } from "../shared/i18n";
import { AddIcon, DuplicateIcon, EditIcon, TallyLightIcon, WarningIcon } from "../shared/icons";
import { refLabel } from "../shared/overlays";
import { Field, IconButton, RemoveButton, Segmented, useInOrder } from "../shared/ui";
import { InputSelect } from "./InputSelect";

const PROTOCOLS: TallyProtocol[] = ["udp", "tcp", "osc", "http", "tsl"];
const WHEN: TallyWhen[] = ["program", "preview", "both"];

/** Nội dung mẫu, để người mới thấy ngay cách dùng biến. */
const SAMPLES: Record<TallyProtocol, Pick<TallyRule, "on" | "off" | "port">> = {
  udp: { on: "{input} {state}", off: "{input} {state}", port: 4000 },
  tcp: { on: "{input} {state}\\r\\n", off: "{input} {state}\\r\\n", port: 4000 },
  osc: { on: "/tally/{input} {tally}", off: "/tally/{input} {tally}", port: 9000 },
  http: { on: "http://127.0.0.1:8080/tally?input={input}&state={state}", off: "http://127.0.0.1:8080/tally?input={input}&state={state}", port: 80 },
  tsl: { on: "", off: "", port: 4000 },
};

const newRule = (): TallyRule => ({
  id: "",
  enabled: true,
  input: null,
  when: "program",
  protocol: "udp",
  host: "",
  ...SAMPLES.udp,
  post: false,
  address: 1,
  repeat: false,
});

const problemText = ({ outcome, detail }: Problem) => [t(`outcome-${outcome}`), detail].filter(Boolean).join(" ");

/** Nhóm Đầu ra tally trong Cài đặt (UC-17). */
export function TallySettings({ backend, inputs }: { backend: PlanBackend; inputs: Input[] | null }) {
  const [view, setView] = useState<TallyView | null>(null);
  const [draft, setDraft] = useState<TallyRule | null>(null);
  useEffect(() => backend.watchTally(setView), [backend]);
  const saves = useInOrder();
  const tests = useInOrder();
  if (!view) return null;
  const { setup, states } = view;
  const save = (rules: TallyRule[], on = setup.on) => {
    // Đổi ngay theo tay, để bấm liền hai ô thì lần sau không đè lên lần trước.
    setView({ ...view, setup: { on, rules } });
    void saves(() => backend.setTally({ on, rules }));
  };
  // Quy tắc vừa lưu phải tới lõi trước, mà chờ thiết bị trả lời thì không được chặn lần lưu sau.
  const test = (id: string, on: boolean) => tests(() => saves(async () => {}).then(() => backend.testTally(id, on)));
  const replace = (rule: TallyRule) => save(setup.rules.map((old) => (old.id === rule.id ? rule : old)));
  if (draft) {
    return (
      <RuleForm
        rule={draft}
        inputs={inputs}
        onCancel={() => setDraft(null)}
        onSave={(rule) => {
          if (setup.rules.some((old) => old.id === rule.id)) replace(rule);
          else save([...setup.rules, rule]);
          setDraft(null);
        }}
      />
    );
  }
  return (
    <>
      <p>{t("tally-out-help")}</p>
      <label className="check">
        <input type="checkbox" checked={setup.on} onChange={(event) => save(setup.rules, event.target.checked)} />
        {t("tally-out-on")}
      </label>
      {setup.rules.length === 0 && <p className="muted">{t("tally-out-none")}</p>}
      <ul className="device-list tally-rules" aria-label={t("tally-out-rules")}>
        {setup.rules.map((rule) => (
          <RuleRow
            key={rule.id}
            rule={rule}
            state={states[rule.id]}
            onEnable={(enabled) => replace({ ...rule, enabled })}
            onTest={(on) => test(rule.id, on)}
            onEdit={() => setDraft(rule)}
            onDuplicate={() => setDraft({ ...rule, id: "" })}
            onRemove={() => save(setup.rules.filter((old) => old.id !== rule.id))}
          />
        ))}
      </ul>
      <button type="button" onClick={() => setDraft(newRule())}>
        <AddIcon aria-hidden />
        {t("tally-out-add")}
      </button>
    </>
  );
}

const target = (rule: TallyRule) => (rule.protocol === "http" ? rule.on : `${rule.host}:${rule.port}`);

function RuleRow(props: {
  rule: TallyRule;
  state: TallyRuleState | undefined;
  onEnable: (on: boolean) => void;
  onTest: (on: boolean) => Promise<void>;
  onEdit: () => void;
  onDuplicate: () => void;
  onRemove: () => void;
}) {
  const { rule, state } = props;
  const [tested, setTested] = useState<string | null>(null);
  const name = rule.input ? refLabel(rule.input) : t("input-choose");
  const problem = state?.missing ? t(`tally-out-missing-${state.missing}`) : state?.problem ? problemText(state.problem) : null;
  const test = (on: boolean) =>
    props.onTest(on).then(
      () => setTested(t(rule.protocol === "udp" || rule.protocol === "osc" || rule.protocol === "tsl" ? "tally-out-tested-udp" : "tally-out-tested")),
      (error) => setTested(problemText(error as Problem)),
    );
  return (
    <li data-off={!rule.enabled}>
      <input type="checkbox" aria-label={t("tally-out-enable", { name })} checked={rule.enabled} onChange={(event) => props.onEnable(event.target.checked)} />
      <div>
        <b>{name}</b>
        <small>
          {t(`tally-when-${rule.when}`)} · {t(`tally-protocol-${rule.protocol}`)} · {target(rule)}
        </small>
      </div>
      <span className="tag" data-tally={state?.lit === "off" ? undefined : state?.lit}>
        <TallyLightIcon aria-hidden />
        {t(`tally-lit-${state?.lit ?? "off"}`)}
      </span>
      <span className="rule-tests">
        <button type="button" disabled={!!state?.missing} aria-label={t("tally-out-test-on", { name })} onClick={() => void test(true)}>
          {t("tally-out-test-on-short")}
        </button>
        <button type="button" disabled={!!state?.missing} aria-label={t("tally-out-test-off", { name })} onClick={() => void test(false)}>
          {t("tally-out-test-off-short")}
        </button>
      </span>
      <IconButton label={t("tally-out-duplicate", { name })} onClick={props.onDuplicate}>
        <DuplicateIcon aria-hidden />
      </IconButton>
      <IconButton label={t("tally-out-edit", { name })} onClick={props.onEdit}>
        <EditIcon aria-hidden />
      </IconButton>
      <RemoveButton label={t("tally-out-delete", { name })} onRemove={props.onRemove} />
      {problem ? (
        <p className="warn" role="status">
          <WarningIcon aria-hidden />
          {problem}
        </p>
      ) : (
        tested && (
          <p className="muted" role="status">
            {tested}
          </p>
        )
      )}
    </li>
  );
}

function RuleForm(props: { rule: TallyRule; inputs: Input[] | null; onSave: (rule: TallyRule) => void; onCancel: () => void }) {
  const [rule, setRule] = useState(props.rule);
  const [port, setPort] = useState(String(rule.port));
  const change = (part: Partial<TallyRule>) => setRule({ ...rule, ...part });
  const { protocol } = rule;
  const web = protocol === "http";
  const number = /^\d{1,5}$/.test(port.trim()) ? Number(port) : 0;
  const portOk = web || (number >= 1 && number <= 65535);
  return (
    <form
      className="camera-form"
      noValidate
      onSubmit={(event) => {
        event.preventDefault();
        if (portOk) props.onSave({ ...rule, port: web ? rule.port : number });
      }}
    >
      <Field label="Input" help={props.inputs ? undefined : t("camera-input-offline")}>
        <InputSelect value={rule.input} inputs={props.inputs} onChange={(input) => change({ input })} />
      </Field>
      <div className="field">
        <label>{t("tally-out-when")}</label>
        <Segmented label={t("tally-out-when")} value={rule.when} options={WHEN.map((value) => ({ value, label: t(`tally-when-${value}`) }))} onChange={(when) => change({ when })} />
      </div>
      <Field label={t("tally-out-protocol")} className="span-2" help={t(`tally-protocol-${protocol}-help`)}>
        <select
          value={protocol}
          onChange={(event) => {
            const next = event.target.value as TallyProtocol;
            setPort(String(SAMPLES[next].port));
            change({ protocol: next, ...SAMPLES[next] });
          }}
        >
          {PROTOCOLS.map((value) => (
            <option key={value} value={value}>
              {t(`tally-protocol-${value}`)}
            </option>
          ))}
        </select>
      </Field>
      {!web && (
        <>
          <Field label={t("camera-host")} help={t("camera-host-help")}>
            <input spellCheck={false} autoComplete="off" placeholder="192.168.1.60" value={rule.host} onChange={(event) => change({ host: event.target.value })} />
          </Field>
          <Field label={t("connect-port")} help={portOk ? undefined : <span className="warn">{t("settings-thumbs-port-bad")}</span>}>
            <input inputMode="numeric" aria-invalid={!portOk} value={port} onChange={(event) => setPort(event.target.value)} />
          </Field>
        </>
      )}
      {protocol === "tsl" ? (
        <>
          <Field label={t("tally-out-label")} help={t("tally-out-label-help")}>
            <input value={rule.on} onChange={(event) => change({ on: event.target.value })} />
          </Field>
          <Field label={t("tally-out-address")} help={t("do-number-range", { min: 0, max: 126 })}>
            <input type="number" min={0} max={126} value={rule.address} onChange={(event) => change({ address: Math.min(126, Math.max(0, Math.round(Number(event.target.value)) || 0)) })} />
          </Field>
        </>
      ) : (
        <>
          <Field label={t(web ? "tally-out-url-on" : "tally-out-text-on")} className="span-2" help={t("tally-out-variables")}>
            <input spellCheck={false} value={rule.on} onChange={(event) => change({ on: event.target.value })} />
          </Field>
          <Field label={t(web ? "tally-out-url-off" : "tally-out-text-off")} className="span-2" help={t("tally-out-off-help")}>
            <input spellCheck={false} value={rule.off} onChange={(event) => change({ off: event.target.value })} />
          </Field>
        </>
      )}
      {web && (
        <label className="check span-2">
          <input type="checkbox" checked={rule.post} onChange={(event) => change({ post: event.target.checked })} />
          {t("tally-out-post")}
        </label>
      )}
      <label className="check span-2">
        <input type="checkbox" checked={rule.repeat} onChange={(event) => change({ repeat: event.target.checked })} />
        {t("tally-out-repeat")}
      </label>
      <div className="dialog-actions span-2">
        <button type="button" onClick={props.onCancel}>
          {t("action-cancel")}
        </button>
        <button className="primary" disabled={!rule.input || !portOk}>
          {t("tally-out-save")}
        </button>
      </div>
    </form>
  );
}
