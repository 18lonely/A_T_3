import { useState } from "react";
import type { CueOverlay } from "../shared/bindings/CueOverlay";
import type { Input } from "../shared/bindings/Input";
import type { InputRef } from "../shared/bindings/InputRef";
import type { OverlayMode } from "../shared/bindings/OverlayMode";
import type { PlaybackView } from "../shared/bindings/PlaybackView";
import type { ShowOverlays } from "../shared/bindings/ShowOverlays";
import { t } from "../shared/i18n";
import { AddIcon, CategoryIcon, DeleteIcon, EditIcon, ManualIcon, OverlayIcon, WarningIcon } from "../shared/icons";
import {
  categoryLabel,
  CHANNELS,
  COLOR_CATEGORIES,
  CUSTOM_CATEGORIES,
  inputOptions,
  isKnown,
  onAirOverlays,
  overlayProblem,
  overlayWarning,
  refId,
  refLabel,
  withChannel,
  type CategoryLabels,
} from "../shared/overlays";
import { Field, IconButton, Menu, Modal, Panel } from "../shared/ui";

const MODES: OverlayMode[] = ["always", "yieldToCue"];

interface Sources {
  inputs: Input[] | null;
  used: InputRef[];
}

function InputSelect(
  props: Sources & {
    label: string;
    value: InputRef | null;
    /** Chữ của lựa chọn trống. */
    empty: string;
    onChange: (ref: InputRef | null) => void;
  },
) {
  const { value, onChange } = props;
  const options = inputOptions(value, props.inputs, props.used);
  return (
    <select
      aria-label={props.label}
      value={value ? refId(value) : ""}
      onChange={(event) => onChange(options.find((ref) => refId(ref) === event.target.value) ?? null)}
    >
      <option value="">{props.empty}</option>
      {options.map((ref) => (
        <option key={refId(ref)} value={refId(ref)}>
          {ref.number > 0 ? `${ref.number}. ${refLabel(ref)}` : refLabel(ref)}
        </option>
      ))}
    </select>
  );
}

/** Nút OVL và bảng overlay chương trình (F-17). */
export function OverlayPanel(
  props: Sources & {
    overlays: ShowOverlays;
    playback: PlaybackView;
    known: ReadonlySet<string> | null;
    onChange: (overlays: ShowOverlays) => void;
    /** Bật tắt ngay một kênh trong vMix. */
    onToggle: (channel: number) => void;
  },
) {
  const { overlays, playback, known, onChange } = props;
  const shown = onAirOverlays(props.inputs);
  const failed = CHANNELS.some((channel) => overlayProblem(playback, channel));
  const channels = CHANNELS.filter((channel) => shown.has(channel));
  return (
    <Panel
      className="overlay-panel"
      label={t("overlay-title")}
      hint={channels.length > 0 ? t("overlay-on-air", { channels: channels.join(", ") }) : t("overlay-none-on-air")}
      trigger={
        <>
          <OverlayIcon aria-hidden />
          OVL
          {channels.length > 0 && <b className="on-air">{channels.join(" ")}</b>}
          {!overlays.auto && <small>{t("overlay-by-hand")}</small>}
          {failed && <WarningIcon className="warn" aria-label={t("overlay-failed")} role="img" aria-hidden={false} />}
        </>
      }
    >
      <header>
        <h3>{t("overlay-title")}</h3>
        <label className="check" title={t("overlay-auto-help")}>
          <input
            type="checkbox"
            checked={overlays.auto}
            onChange={(event) => onChange({ ...overlays, auto: event.target.checked })}
          />
          {t("overlay-auto")}
        </label>
      </header>
      <ul>
        {CHANNELS.map((channel) => {
          const row = overlays.channels.find((o) => o.channel === channel);
          const live = shown.get(channel);
          const problem = overlayProblem(playback, channel);
          const missing = row && !isKnown(row.input, known);
          const set = (change: Partial<NonNullable<typeof row>>) =>
            row && onChange(withChannel(overlays, channel, { ...row, ...change }));
          return (
            <li key={channel}>
              <span className="channel" data-on={live !== undefined} title={live && t("overlay-shows", { title: live.title })}>
                {channel}
              </span>
              <InputSelect
                label={t("overlay-input", { channel })}
                value={row?.input ?? null}
                empty={t("overlay-unassigned")}
                inputs={props.inputs}
                used={props.used}
                onChange={(input) =>
                  onChange(
                    withChannel(
                      overlays,
                      channel,
                      // Gán input chưa phải là bật, để không có gì bất ngờ lên hình khi đang phát.
                      input && { channel, active: row?.active ?? false, mode: row?.mode ?? "always", input },
                    ),
                  )
                }
              />
              <label className="check" title={t("overlay-active-help")}>
                <input
                  type="checkbox"
                  aria-label={t("overlay-active-channel", { channel })}
                  disabled={!row}
                  checked={row?.active ?? false}
                  onChange={(event) => set({ active: event.target.checked })}
                />
                {t("overlay-active")}
              </label>
              <select
                aria-label={t("overlay-mode", { channel })}
                title={t(`overlay-${row?.mode ?? "always"}-help`)}
                disabled={!row?.active}
                value={row?.mode ?? "always"}
                onChange={(event) => set({ mode: event.target.value as OverlayMode })}
              >
                {MODES.map((mode) => (
                  <option key={mode} value={mode}>
                    {t(`overlay-${mode}`)}
                  </option>
                ))}
              </select>
              <button
                type="button"
                className="manual"
                data-on={live !== undefined}
                disabled={!row && !live}
                aria-label={t(live ? "overlay-off-now" : "overlay-on-now", { channel })}
                title={`${t(live ? "overlay-off-now" : "overlay-on-now", { channel })} (Ctrl+Shift+${channel})`}
                onClick={() => props.onToggle(channel)}
              >
                <ManualIcon aria-hidden />
                {t(live ? "overlay-off" : "overlay-on-short")}
              </button>
              {(problem || missing) && (
                <p className="warn">
                  <WarningIcon aria-hidden />
                  {problem
                    ? [t(`outcome-${problem.outcome}`), problem.detail].filter(Boolean).join(" ")
                    : t("waiting-input-help")}
                </p>
              )}
            </li>
          );
        })}
      </ul>
      <p className="muted">{t(overlays.auto ? (playback.state === "idle" ? "overlay-help" : "overlay-help-live") : "overlay-auto-off")}</p>
    </Panel>
  );
}

/** Nút CAT: chuyển tab danh mục trong vMix (F-18). */
export function CategoryMenu(props: { labels: CategoryLabels; onSelect: (id: string) => void; onEdit: () => void }) {
  const { labels } = props;
  return (
    <Menu
      label={t("category-title")}
      trigger={
        <>
          <CategoryIcon aria-hidden />
          CAT
        </>
      }
    >
      <h4>{t("category-title")}</h4>
      {[...COLOR_CATEGORIES, ...CUSTOM_CATEGORIES.filter((id) => labels[id])].map((id) => (
        <button key={id} type="button" title={id} onClick={() => props.onSelect(id)}>
          <i className="category" data-category={id} />
          {categoryLabel(id, labels)}
        </button>
      ))}
      <hr />
      <button type="button" onClick={props.onEdit}>
        <EditIcon aria-hidden />
        {t("category-edit")}
      </button>
    </Menu>
  );
}

export function CategoryDialog(props: {
  labels: CategoryLabels;
  onClose: () => void;
  onSave: (labels: Record<string, string>) => void;
}) {
  const [draft, setDraft] = useState(props.labels);
  const field = (id: string) => (
    <Field key={id} label={categoryLabel(id, {})}>
      <input
        maxLength={30}
        value={draft[id] ?? ""}
        onChange={(event) => setDraft({ ...draft, [id]: event.target.value })}
      />
    </Field>
  );
  return (
    <Modal title={t("category-edit-title")} onClose={props.onClose}>
      <form
        className="category-labels"
        onSubmit={(event) => {
          event.preventDefault();
          props.onSave(Object.fromEntries(Object.entries(draft).map(([id, label]) => [id, label ?? ""])));
        }}
      >
        <p className="muted">{t("category-edit-help")}</p>
        <div>{CUSTOM_CATEGORIES.map(field)}</div>
        <h3>{t("category-colors")}</h3>
        <div>{COLOR_CATEGORIES.map(field)}</div>
        <div className="dialog-actions">
          <button type="button" onClick={props.onClose}>
            {t("action-cancel")}
          </button>
          <button className="primary">{t("action-save")}</button>
        </div>
      </form>
    </Modal>
  );
}

/** Phần overlay trong trình sửa cue: overlay chỉ hiện khi cue chạy. */
export function CueOverlays(
  props: Sources & {
    value: CueOverlay[];
    overlays: ShowOverlays;
    onChange: (value: CueOverlay[]) => void;
  },
) {
  const { value, overlays, inputs, onChange } = props;
  const free = CHANNELS.filter((channel) => !value.some((o) => o.channel === channel));
  const known = inputs && new Set(inputs.flatMap((input) => [input.key, String(input.number)]));
  const replace = (index: number, change: Partial<CueOverlay>) =>
    onChange(value.map((overlay, at) => (at === index ? { ...overlay, ...change } : overlay)));
  return (
    <fieldset className="field span-3 cue-overlays">
      <legend>{t("cue-overlays")}</legend>
      {value.map((overlay, index) => {
        const assigned = overlays.channels.find((o) => o.channel === overlay.channel);
        const warning = overlayWarning(overlay, overlays.channels, known);
        return (
          <div key={index}>
            <select
              aria-label={t("cue-overlay-channel")}
              value={overlay.channel}
              onChange={(event) => replace(index, { channel: Number(event.target.value) })}
            >
              {CHANNELS.filter((channel) => channel === overlay.channel || free.includes(channel)).map((channel) => (
                <option key={channel} value={channel}>
                  {t("cue-overlay", { number: channel })}
                </option>
              ))}
            </select>
            <InputSelect
              label={t("overlay-input", { channel: overlay.channel })}
              value={overlay.input}
              empty={
                assigned ? t("cue-overlay-assigned", { title: refLabel(assigned.input) }) : t("cue-overlay-choose")
              }
              inputs={inputs}
              used={props.used}
              onChange={(input) => replace(index, { input })}
            />
            <IconButton
              label={t("cue-overlay-remove", { number: overlay.channel })}
              onClick={() => onChange(value.toSpliced(index, 1))}
            >
              <DeleteIcon aria-hidden />
            </IconButton>
            {warning && (
              <small className="warn">
                <WarningIcon aria-hidden />
                {t(`cue-overlay-${warning}`, { number: overlay.channel })}
              </small>
            )}
          </div>
        );
      })}
      <button
        type="button"
        disabled={free.length === 0}
        onClick={() => onChange([...value, { channel: free[0]!, input: null }])}
      >
        <AddIcon aria-hidden />
        {t("cue-overlay-add")}
      </button>
      {value.length === 0 && <small>{t("cue-overlays-help")}</small>}
    </fieldset>
  );
}
