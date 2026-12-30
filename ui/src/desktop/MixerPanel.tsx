import { useMemo, useState } from "react";
import type { Backend } from "../shared/backend";
import type { Input } from "../shared/bindings/Input";
import type { MixerSetup } from "../shared/bindings/MixerSetup";
import type { MixerView } from "../shared/bindings/MixerView";
import type { VmixState } from "../shared/bindings/VmixState";
import type { VolumeGroup } from "../shared/bindings/VolumeGroup";
import { findInput, inputRef } from "../shared/commands";
import { fold } from "../shared/format";
import { t } from "../shared/i18n";
import { AddIcon, ClearIcon, GroupIcon, SearchIcon } from "../shared/icons";
import { MixerStrips, type MixerActions } from "../shared/Mixer";
import { OutputSources, OutputSwitches } from "../shared/Outputs";
import { mixerModel } from "../shared/strips";
import { refId, refLabel } from "../shared/overlays";
import { Field, IconButton, Modal, RemoveButton } from "../shared/ui";

interface Props {
  backend: Backend;
  onOutputError: (error: unknown) => void;
  vmix: VmixState;
  view: MixerView;
  setup: MixerSetup;
  /** Vì sao chưa điều khiển được. */
  blocked: string | null;
  actions: MixerActions;
  /** `null` khi chưa mở kế hoạch: nhóm và ghim lưu cùng kế hoạch. */
  onChange: ((setup: MixerSetup) => void) | null;
}

/** Bảng Mixer (S11). */
export function MixerPanel(props: Props) {
  const { vmix, view, setup, blocked, actions, onChange } = props;
  const [sources, setSources] = useState(false);
  const outputs = { backend: props.backend, vmix, disabled: blocked !== null, onError: props.onOutputError };
  const [query, setQuery] = useState("");
  const [edited, setEdited] = useState<VolumeGroup | null>(null);
  const model = useMemo(() => mixerModel(vmix, view, setup, query), [vmix, view, setup, query]);
  const editing = useMemo<MixerActions>(
    () =>
      onChange
        ? {
            ...actions,
            pin: (id, on) => onChange({ ...setup, pins: on ? [...setup.pins, id] : setup.pins.filter((old) => old !== id) }),
            editGroup: (id) => setEdited(setup.groups.find((group) => group.id === id) ?? null),
          }
        : actions,
    [actions, onChange, setup],
  );
  const empty = model.pinned.length + model.buses.length + model.groups.length + model.inputs.length === 0;
  return (
    <div className="mixer">
      <div className="toolbar">
        <h2>{t("mixer-title")}</h2>
        <div className="search">
          <SearchIcon aria-hidden />
          <input
            aria-label={t("mixer-search")}
            placeholder={t("mixer-search")}
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            onKeyDown={(event) => event.key === "Escape" && setQuery("")}
          />
          {query && (
            <IconButton label={t("inputs-search-clear")} onClick={() => setQuery("")}>
              <ClearIcon aria-hidden />
            </IconButton>
          )}
        </div>
        <button
          type="button"
          disabled={!onChange}
          title={onChange ? undefined : t("mixer-group-needs-plan")}
          onClick={() => setEdited({ id: "", name: "", members: [] })}
        >
          <AddIcon aria-hidden />
          {t("mixer-group-add")}
        </button>
      </div>
      {blocked && <p className="warn panel-note">{blocked}</p>}
      <div className="panel-scroll">
        <OutputSwitches {...outputs} />
        <button type="button" className="sources-toggle" aria-expanded={sources} onClick={() => setSources(!sources)}>
          <GroupIcon className="chevron" aria-hidden />
          {t("output-sources")}
        </button>
        {sources && <OutputSources {...outputs} />}
        <MixerStrips model={model} pins={setup.pins} disabled={blocked !== null} actions={editing} />
        {empty && <p className="empty">{query ? t("inputs-no-match", { query }) : t("mixer-empty")}</p>}
      </div>
      {edited && onChange && (
        <GroupDialog
          group={edited}
          fadeMs={setup.fadeMs}
          inputs={vmix.inputs}
          onClose={() => setEdited(null)}
          onSave={(group, fadeMs) => {
            const others = setup.groups.filter((old) => old.id !== group.id || group.id === "");
            const at = setup.groups.findIndex((old) => old.id === group.id && group.id !== "");
            onChange({ ...setup, fadeMs, groups: others.toSpliced(at < 0 ? others.length : at, 0, group) });
            setEdited(null);
          }}
          onDelete={() => {
            onChange({
              ...setup,
              groups: setup.groups.filter((old) => old.id !== edited.id),
              pins: setup.pins.filter((pin) => pin !== `group:${edited.id}`),
            });
            setEdited(null);
          }}
        />
      )}
    </div>
  );
}

function GroupDialog(props: {
  group: VolumeGroup;
  fadeMs: number;
  inputs: Input[];
  onSave: (group: VolumeGroup, fadeMs: number) => void;
  onDelete: () => void;
  onClose: () => void;
}) {
  const { group, inputs } = props;
  const [name, setName] = useState(group.name);
  const [members, setMembers] = useState(group.members);
  const [fade, setFade] = useState(String(props.fadeMs));
  const [query, setQuery] = useState("");
  const sounding = inputs.filter((input) => input.volume !== null);
  // Thành viên không còn trong vMix vẫn hiện, để biết và bỏ được.
  const missing = group.members.filter((ref) => !findInput(inputs, ref));
  const chosen = new Set(members.map(refId));
  const wanted = fold(query);
  const fadeOk = /^\d{1,5}$/.test(fade.trim()) && Number(fade) <= 10_000;
  const toggle = (ref: ReturnType<typeof inputRef>, on: boolean) =>
    setMembers(on ? [...members, ref] : members.filter((old) => refId(old) !== refId(ref)));
  const row = (ref: ReturnType<typeof inputRef>, lost: boolean) => (
    <label key={refId(ref)} className="check" data-lost={lost}>
      <input type="checkbox" checked={chosen.has(refId(ref))} onChange={(event) => toggle(ref, event.target.checked)} />
      <b>{lost ? "–" : ref.number}</b>
      <span>{refLabel(ref)}</span>
      {lost && <small className="warn">{t("waiting-input")}</small>}
    </label>
  );
  return (
    <Modal title={t(group.id ? "mixer-group-edit-title" : "mixer-group-new-title")} onClose={props.onClose}>
      <form
        className="group-form"
        onSubmit={(event) => {
          event.preventDefault();
          if (name.trim() && fadeOk) props.onSave({ ...group, name, members }, Number(fade));
        }}
      >
        <Field label={t("mixer-group-name")}>
          <input data-focus maxLength={50} placeholder={t("mixer-group-name-example")} value={name} onChange={(event) => setName(event.target.value)} />
        </Field>
        <Field label={t("mixer-group-members", { count: members.length })}>
          <input placeholder={t("command-input-search")} value={query} onChange={(event) => setQuery(event.target.value)} />
        </Field>
        <div className="group-members">
          {missing.map((ref) => row(ref, true))}
          {sounding.filter((input) => fold(`${input.number} ${input.title}`).includes(wanted)).map((input) => row(inputRef(input), false))}
        </div>
        <Field label={t("mixer-fade")} help={t("mixer-fade-help")}>
          <input inputMode="numeric" aria-invalid={!fadeOk} value={fade} onChange={(event) => setFade(event.target.value)} />
        </Field>
        <div className="dialog-actions">
          {group.id && <RemoveButton label={t("mixer-group-delete")} onRemove={props.onDelete} />}
          <button type="button" onClick={props.onClose}>
            {t("action-cancel")}
          </button>
          <button className="primary" disabled={!name.trim() || !fadeOk}>
            {t("action-save")}
          </button>
        </div>
      </form>
    </Modal>
  );
}
