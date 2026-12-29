import { useEffect, useRef, useState } from "react";
import type { PlanBackend } from "../shared/backend";
import type { Action } from "../shared/bindings/Action";
import type { ActionGroup } from "../shared/bindings/ActionGroup";
import type { ActionSpec } from "../shared/bindings/ActionSpec";
import type { Assignment } from "../shared/bindings/Assignment";
import type { Control } from "../shared/bindings/Control";
import type { ControlSetup } from "../shared/bindings/ControlSetup";
import type { ControlView } from "../shared/bindings/ControlView";
import type { DeviceKind } from "../shared/bindings/DeviceKind";
import type { Input } from "../shared/bindings/Input";
import type { PtzView } from "../shared/bindings/PtzView";
import type { SignalMode } from "../shared/bindings/SignalMode";
import type { SignalValue } from "../shared/bindings/SignalValue";
import { BUSES, effects, functionLabel } from "../shared/commands";
import { actionLabel, actionName, controlLabel, deviceLabel, findSpec, incomplete, modesFor, newAssignment, signalLabel, VIRTUAL, VIRTUAL_KEEP } from "../shared/controls";
import { fold, today } from "../shared/format";
import { t } from "../shared/i18n";
import { AddIcon, BusyIcon, DuplicateIcon, EditIcon, ExportFileIcon, ImportIcon, LearnIcon, WarningIcon } from "../shared/icons";
import { Stick } from "../shared/PtzCard";
import { Field, IconButton, Modal, RemoveButton, Tabs, useStored } from "../shared/ui";
import { CameraSetup } from "./CameraSetup";
import { InputSelect } from "./InputSelect";

export type DeviceTab = "midi" | "joystick" | "camera";
const TABS: DeviceTab[] = ["midi", "joystick", "camera"];
const GROUPS: ActionGroup[] = ["plan", "vmix", "ptz", "audio", "replay"];

interface Props {
  backend: PlanBackend;
  tab: DeviceTab | null;
  view: ControlView;
  ptz: PtzView;
  inputs: Input[] | null;
  onClose: () => void;
  onDone: (title: string) => void;
  onFileError: (kind: "open" | "save", path: string, error: unknown) => void;
}

/** Gán MIDI, joystick và khai báo camera (S14). */
export function DevicesDialog(props: Props) {
  const { backend } = props;
  // Đổi ngay theo tay, để bấm liền hai ô thì lần sau không đè lên lần trước. Lõi trả lời thì theo lõi.
  const [pending, setPending] = useState<ControlSetup | null>(null);
  const answered = JSON.stringify(props.view.setup);
  useEffect(() => setPending(null), [answered]);
  const view = pending ? { ...props.view, setup: pending } : props.view;
  const [stored, setTab] = useStored<DeviceTab>("devices-tab", "midi");
  // Mở từ bảng PTZ thì vào thẳng thẻ camera, bấm thẻ khác thì theo người dùng.
  const [forced, setForced] = useState(props.tab);
  const tab = forced ?? stored;
  const [specs, setSpecs] = useState<ActionSpec[]>([]);
  const [draft, setDraft] = useState<Assignment | null>(null);
  useEffect(() => void backend.actions().then(setSpecs), [backend]);
  const close = () => {
    void backend.learnControl(false);
    props.onClose();
  };
  const setup = view.setup;
  const save = (change: Partial<ControlSetup>) => {
    const next = { ...setup, ...change };
    setPending(next);
    void backend.setControls(next);
  };
  return (
    <Modal
      wide
      title={t("devices-title")}
      onClose={close}
      footer={
        <>
          <span className="muted settings-saved">{t("settings-saved")}</span>
          <button type="button" className="primary" onClick={close}>
            {t("action-close")}
          </button>
        </>
      }
    >
      <Tabs
        value={tab}
        onChange={(next) => {
          setForced(null);
          setTab(next);
          setDraft(null);
        }}
        options={TABS.map((value) => ({ value, label: t(`devices-tab-${value}`) }))}
      />
      <div className="settings devices" data-tab={tab}>
        {tab === "camera" ? (
          <CameraSetup backend={backend} inputs={props.inputs} view={props.ptz} />
        ) : draft ? (
          <AssignmentForm
            {...props}
            view={view}
            key={draft.id}
            kind={tab}
            specs={specs}
            assignment={draft}
            onCancel={() => setDraft(null)}
            onSave={(assignment) => {
              const known = assignment.id !== "" && setup.assignments.some((old) => old.id === assignment.id);
              save({ assignments: known ? setup.assignments.map((old) => (old.id === assignment.id ? assignment : old)) : [...setup.assignments, assignment] });
              setDraft(null);
            }}
          />
        ) : (
          <Assignments {...props} view={view} kind={tab} specs={specs} save={save} onEdit={setDraft} />
        )}
      </div>
    </Modal>
  );
}

function Assignments(
  props: Props & { kind: DeviceKind; specs: ActionSpec[]; save: (change: Partial<ControlSetup>) => void; onEdit: (assignment: Assignment) => void },
) {
  const { backend, view, kind, specs, ptz, save } = props;
  const { setup, conflicts } = view;
  // Phép gán chưa học tín hiệu thì hiện ở cả hai thẻ.
  const list = setup.assignments.filter(({ signal }) => !signal || signal.device.kind === kind);
  const devices = view.devices.filter(({ device }) => device.kind === kind);
  const replace = (next: Assignment) => save({ assignments: setup.assignments.map((old) => (old.id === next.id ? next : old)) });
  const clash = list.filter(({ id }) => conflicts.includes(id));
  return (
    <>
      <div className="device-power">
        <label className="check">
          <input type="checkbox" checked={setup[kind]} onChange={(event) => save({ [kind]: event.target.checked })} />
          {t(`devices-use-${kind}`)}
        </label>
        <small>{t(`devices-use-${kind}-help`)}</small>
        {setup[kind] && (
          <ul aria-label={t("devices-found")}>
            {devices.length === 0 && <li className="muted">{t("devices-none")}</li>}
            {devices.map(({ device, state }) => (
              <li key={device.name} data-warn={state === "busy"}>
                {state === "busy" && <WarningIcon aria-hidden />}
                {device.name}
                {state === "busy" && ` · ${t("devices-busy")}`}
              </li>
            ))}
          </ul>
        )}
      </div>
      <VirtualDevice backend={backend} kind={kind} />
      {clash.length > 0 && (
        <p className="warn device-clash" role="status">
          <WarningIcon aria-hidden />
          {t("assign-clash", { count: clash.length })}
        </p>
      )}
      {list.length === 0 && <p className="muted">{t("assign-none")}</p>}
      <ul className="device-list" aria-label={t("assign-list")}>
        {list.map((assignment) => {
          const spec = findSpec(specs, assignment.action);
          const label = actionLabel(assignment.action, spec, ptz.cameras);
          const warn = conflicts.includes(assignment.id)
            ? t("assign-clash-one")
            : !assignment.signal
              ? t("assign-no-signal")
              : specs.length > 0 && incomplete(assignment.action, spec)
                ? t("assign-incomplete")
                : null;
          return (
            <li key={assignment.id} data-off={!assignment.enabled}>
              <input type="checkbox" aria-label={t("assign-enable", { name: label })} checked={assignment.enabled} onChange={(event) => replace({ ...assignment, enabled: event.target.checked })} />
              <div>
                <b>{label}</b>
                <small>{assignment.signal ? signalLabel(assignment.signal) : t("assign-no-signal")}</small>
              </div>
              {warn && (
                <span className="device-state" data-warn>
                  <WarningIcon aria-hidden />
                  {warn}
                </span>
              )}
              <IconButton label={t("assign-duplicate", { name: label })} onClick={() => props.onEdit({ ...assignment, id: "", signal: null })}>
                <DuplicateIcon aria-hidden />
              </IconButton>
              <IconButton label={t("assign-edit", { name: label })} onClick={() => props.onEdit(assignment)}>
                <EditIcon aria-hidden />
              </IconButton>
              <RemoveButton label={t("assign-delete", { name: label })} onRemove={() => save({ assignments: setup.assignments.filter((old) => old.id !== assignment.id) })} />
            </li>
          );
        })}
      </ul>
      <div className="actions">
        <button type="button" className="primary" onClick={() => props.onEdit(newAssignment())}>
          <AddIcon aria-hidden />
          {t("assign-add")}
        </button>
        <button type="button" onClick={() => void importFile(props)}>
          <ImportIcon aria-hidden />
          {t("assign-import")}
        </button>
        <button type="button" disabled={setup.assignments.length === 0} onClick={() => void exportFile(props)}>
          <ExportFileIcon aria-hidden />
          {t("assign-export")}
        </button>
      </div>
    </>
  );
}

async function importFile({ backend, onDone, onFileError }: Props) {
  const path = await backend.pickControls();
  if (!path) return;
  try {
    onDone(t("assign-imported", { count: await backend.importControls(path) }));
  } catch (error) {
    onFileError("open", path, error);
  }
}

async function exportFile({ backend, onDone, onFileError }: Props) {
  const path = await backend.pickSave(`${t("assign-file-name")}-${today()}`, "json");
  if (!path) return;
  try {
    await backend.exportControls(path);
    onDone(t("assign-exported"));
  } catch (error) {
    onFileError("save", path, error);
  }
}

function AssignmentForm(
  props: Props & { kind: DeviceKind; specs: ActionSpec[]; assignment: Assignment; onSave: (assignment: Assignment) => void; onCancel: () => void },
) {
  const { backend, view, specs, ptz, inputs } = props;
  const [draft, setDraft] = useState(props.assignment);
  const [query, setQuery] = useState("");
  const spec = findSpec(specs, draft.action);
  const modes = modesFor(draft.signal?.control, spec);
  const mode: SignalMode = modes.includes(draft.mode) ? draft.mode : "absolute";
  const change = (part: Partial<Assignment>) => setDraft((old) => ({ ...old, ...part }));
  const act = (part: Partial<Action>) => setDraft((old) => ({ ...old, action: { ...old.action, ...part } }));
  // Kết quả học của lần trước còn nằm trong lõi, nên chỉ nhận sau khi bấm nút ở đây.
  const waiting = useRef(false);
  const start = () => {
    waiting.current = true;
    void backend.learnControl(!view.learning);
  };
  useEffect(() => {
    if (!waiting.current || view.learning || !view.learned) return;
    waiting.current = false;
    change({ signal: view.learned });
  }, [view.learning, view.learned]);
  useEffect(() => () => void backend.learnControl(false), [backend]);
  const clash =
    draft.signal &&
    view.setup.assignments.find((old) => old.id !== draft.id && old.enabled && JSON.stringify(old.signal) === JSON.stringify(draft.signal));
  const match = (one: ActionSpec) => fold(`${actionName(one)} ${one.name}`).includes(fold(query).trim());
  const number = spec?.params.find((param) => param.type === "number");
  const twoSided = spec?.kind === "axis" || spec?.kind === "steps" || spec?.kind === "level";
  return (
    <form
      className="assign-form"
      noValidate
      onSubmit={(event) => {
        event.preventDefault();
        props.onSave({ ...draft, mode });
      }}
    >
      <VirtualDevice backend={backend} kind={props.kind} />
      <section>
        <h3>{t("assign-signal")}</h3>
        <div className="learn" data-learning={view.learning}>
          <button type="button" className={view.learning ? "armed" : "primary"} onClick={start}>
            {view.learning ? <BusyIcon aria-hidden /> : <LearnIcon aria-hidden />}
            {t(view.learning ? "assign-learning" : draft.signal ? "assign-learn-again" : "assign-learn")}
          </button>
          <span role="status">
            {view.learning ? t(`assign-learn-${props.kind}`) : draft.signal ? <b>{signalLabel(draft.signal)}</b> : <span className="muted">{t("assign-learn-help")}</span>}
          </span>
        </div>
        {clash && (
          <p className="warn device-clash" role="alert">
            <WarningIcon aria-hidden />
            {t("assign-clash-with", { name: actionLabel(clash.action, findSpec(specs, clash.action), ptz.cameras) })}
          </p>
        )}
      </section>
      <section>
        <h3>{t("assign-action")}</h3>
        <input aria-label={t("assign-search")} placeholder={t("assign-search")} value={query} onChange={(event) => setQuery(event.target.value)} />
        <div className="action-list" role="listbox" aria-label={t("assign-action")}>
          {GROUPS.map((group) => {
            const found = specs.filter((one) => one.group === group && match(one));
            return (
              found.length > 0 && (
                <div key={group} role="group" aria-label={t(`do-group-${group}`)}>
                  <h4>{t(`do-group-${group}`)}</h4>
                  {found.map((one) => (
                    <button key={one.name} type="button" role="option" aria-selected={one === spec} onClick={() => act({ group, name: one.name, number: null })}>
                      {actionName(one)}
                    </button>
                  ))}
                </div>
              )
            );
          })}
        </div>
      </section>
      <section className="assign-params">
        <p className="muted span-2">{spec && t(`do-kind-${spec.kind}`)}</p>
        {number?.type === "number" && (
          <Field label={t(`do-number-${draft.action.group}-${draft.action.name}`)} help={t("do-number-range", { min: number.min, max: number.max })}>
            <input
              type="number"
              min={number.min}
              max={number.max}
              value={draft.action.number ?? number.usual}
              onChange={(event) => act({ number: Math.min(number.max, Math.max(number.min, Math.round(Number(event.target.value)) || number.min)) })}
            />
          </Field>
        )}
        {spec?.params.some((param) => param.type === "input") && (
          <Field label="Input">
            <InputSelect value={draft.action.input} inputs={inputs} onChange={(input) => act({ input })} />
          </Field>
        )}
        {spec?.params.some((param) => param.type === "bus") && (
          <Field label="Bus">
            <select value={draft.action.bus ?? ""} onChange={(event) => act({ bus: event.target.value || null })}>
              <option value="">{t("do-bus-choose")}</option>
              {BUSES.filter((bus) => bus !== "M").map((bus) => (
                <option key={bus}>{bus}</option>
              ))}
            </select>
          </Field>
        )}
        {spec?.params.some((param) => param.type === "effect") && (
          <Field label={t("do-effect")}>
            <select value={draft.action.effect ?? "Cut"} onChange={(event) => act({ effect: event.target.value })}>
              {effects().map((name) => (
                <option key={name} value={name}>
                  {functionLabel(name)}
                </option>
              ))}
            </select>
          </Field>
        )}
        {spec?.params.some((param) => param.type === "camera") && (
          <Field label="Camera">
            <select value={draft.action.camera ?? ""} onChange={(event) => act({ camera: event.target.value || null })}>
              <option value="">{t("do-camera-active")}</option>
              {ptz.cameras.map((camera) => (
                <option key={camera.id} value={camera.id}>
                  {camera.name}
                </option>
              ))}
            </select>
          </Field>
        )}
        {modes.length > 1 && (
          <Field label={t("assign-mode")} help={t("assign-mode-help")}>
            <select value={mode} onChange={(event) => change({ mode: event.target.value as SignalMode })}>
              {modes.map((value) => (
                <option key={value} value={value}>
                  {t(`assign-mode-${value}`)}
                </option>
              ))}
            </select>
          </Field>
        )}
        {twoSided && (
          <Field label={t("assign-sensitivity", { value: draft.sensitivity.toFixed(1).replace(".", ",") })} help={t("assign-sensitivity-help")}>
            <input type="range" min={0.1} max={5} step={0.1} value={draft.sensitivity} onChange={(event) => change({ sensitivity: Number(event.target.value) })} />
          </Field>
        )}
        <label className="check span-2">
          <input type="checkbox" checked={draft.invert} onChange={(event) => change({ invert: event.target.checked })} />
          {t("assign-invert")}
        </label>
      </section>
      <div className="dialog-actions">
        <button type="button" onClick={props.onCancel}>
          {t("action-cancel")}
        </button>
        <button className="primary" disabled={!draft.signal || incomplete(draft.action, spec)}>
          {t("assign-save")}
        </button>
      </div>
    </form>
  );
}

/** Thiết bị ảo để thử khi chưa có thiết bị (FR-56). Tín hiệu đi cùng đường với thiết bị thật. */
function VirtualDevice({ backend, kind }: { backend: PlanBackend; kind: DeviceKind }) {
  const [open, setOpen] = useStored<"open" | "closed">("virtual-device", "closed");
  const [knob, setKnob] = useState(64);
  const stick = useRef({ x: 0, y: 0, timer: undefined as ReturnType<typeof setInterval> | undefined });
  const send = (control: Control, value: SignalValue) => void backend.virtualSignal({ device: { kind, name: VIRTUAL }, control, value });
  const move = (x: number, y: number) => {
    const now = stick.current;
    if (x !== now.x) send({ type: "axis", code: 1 }, { type: "axis", value: x });
    if (y !== now.y) send({ type: "axis", code: 2 }, { type: "axis", value: y });
    [now.x, now.y] = [x, y];
    if (x === 0 && y === 0) {
      clearInterval(now.timer);
      now.timer = undefined;
    } else {
      now.timer ??= setInterval(() => {
        send({ type: "axis", code: 1 }, { type: "axis", value: now.x });
        send({ type: "axis", code: 2 }, { type: "axis", value: now.y });
      }, VIRTUAL_KEEP);
    }
  };
  useEffect(() => () => clearInterval(stick.current.timer), []);
  const cc: Control = { type: "cc", channel: 1, number: 20 };
  const turn: Control = { type: "cc", channel: 1, number: 21 };
  const step = (raw: number) => send(turn, { type: "level", value: raw / 127 });
  return (
    <details className="virtual" open={open === "open"} onToggle={(event) => setOpen(event.currentTarget.open ? "open" : "closed")}>
      <summary>{t(`virtual-${kind}`)}</summary>
      <p className="muted">{t("virtual-help")}</p>
      <div className="virtual-board">
        {kind === "joystick" ? (
          <Stick label={t("virtual-stick")} disabled={false} onMove={move} onDrop={() => move(0, 0)} />
        ) : (
          <>
            <label className="virtual-knob">
              <span>{controlLabel(cc)}</span>
              <input
                type="range"
                min={0}
                max={127}
                value={knob}
                onChange={(event) => {
                  const raw = Number(event.target.value);
                  setKnob(raw);
                  send(cc, { type: "level", value: raw / 127 });
                }}
              />
            </label>
            <span className="virtual-turn" role="group" aria-label={t("virtual-turn")}>
              <button type="button" title={t("virtual-turn-back")} aria-label={t("virtual-turn-back")} onClick={() => step(127)}>
                −
              </button>
              <span>{controlLabel(turn)}</span>
              <button type="button" title={t("virtual-turn-on")} aria-label={t("virtual-turn-on")} onClick={() => step(1)}>
                +
              </button>
            </span>
          </>
        )}
        {[1, 2, 3, 4].map((number) => {
          const control: Control = kind === "joystick" ? { type: "button", code: number } : { type: "note", channel: 1, number: 35 + number };
          return <VirtualButton key={number} label={controlLabel(control)} onPress={() => send(control, { type: "press" })} onRelease={() => send(control, { type: "release" })} />;
        })}
      </div>
      <p className="muted">{t("virtual-name", { name: deviceLabel(VIRTUAL) })}</p>
    </details>
  );
}

function VirtualButton(props: { label: string; onPress: () => void; onRelease: () => void }) {
  const down = useRef(false);
  const end = () => {
    if (down.current) props.onRelease();
    down.current = false;
  };
  const start = () => {
    if (!down.current) props.onPress();
    down.current = true;
  };
  return (
    <button
      type="button"
      className="press-hold"
      onPointerDown={(event) => {
        event.currentTarget.setPointerCapture?.(event.pointerId);
        start();
      }}
      onPointerUp={end}
      onPointerCancel={end}
      onLostPointerCapture={end}
      onKeyDown={(event) => {
        if (event.code !== "Space" && event.code !== "Enter") return;
        event.preventDefault();
        if (!event.repeat) start();
      }}
      onKeyUp={end}
      onBlur={end}
    >
      {props.label}
    </button>
  );
}
