import { useMemo, useState, type DragEvent } from "react";
import type { Cue } from "../shared/bindings/Cue";
import type { CueColor } from "../shared/bindings/CueColor";
import type { CueItem } from "../shared/bindings/CueItem";
import type { Input } from "../shared/bindings/Input";
import type { InputRef } from "../shared/bindings/InputRef";
import type { ShowInfo } from "../shared/bindings/ShowInfo";
import type { ShowOverlays } from "../shared/bindings/ShowOverlays";
import { itemIcon } from "../shared/commandIcons";
import { holdSeconds, isMissing, itemLabel, putsOnAir } from "../shared/commands";
import { length, parseLength } from "../shared/format";
import { t } from "../shared/i18n";
import { DragIcon, DuplicateIcon, LineBreakIcon, MoveDownIcon, MoveUpIcon, WarningIcon } from "../shared/icons";
import { CommandBuilder } from "./CommandBuilder";
import { dragKind, dropped, landing, lowerHalf, startDrag } from "./dnd";
import { CueOverlays } from "./Overlays";
import { AFTER } from "./Timeline";
import { CommandThumb } from "../shared/thumbs";
import { Field, IconButton, Modal, RemoveButton, Tabs } from "../shared/ui";

const COLORS: CueColor[] = [
  "blue",
  "cyan",
  "turquoise",
  "green",
  "lime",
  "yellow",
  "amber",
  "orange",
  "red",
  "pink",
  "violet",
  "indigo",
  "grayLight",
  "gray",
  "grayDark",
  "contrast",
];

interface Props {
  cue: Cue;
  /** Mở thẳng vào lệnh này, `null` là mở phần dữ liệu cơ bản. */
  item: string | null;
  position: number;
  info: ShowInfo;
  overlays: ShowOverlays;
  inputs: Input[] | null;
  /** Input đã dùng trong kế hoạch, để vẫn chọn được khi chưa nối vMix. */
  used: InputRef[];
  /** Chạy thử một lệnh. Trả về lý do nếu không chạy được. */
  onTry: (item: CueItem) => Promise<string | null>;
  onSave: (cue: Cue) => Promise<boolean>;
  onClose: () => void;
}

export function CueEditor({ cue, item, position, info, overlays, inputs, used, onTry, onSave, onClose }: Props) {
  const [tab, setTab] = useState<"basic" | "commands">(item ? "commands" : "basic");
  const [draft, setDraft] = useState(cue);
  const [lengthText, setLengthText] = useState(length(cue.length));
  const [asking, setAsking] = useState(false);
  const [pending, setPending] = useState(false);

  const seconds = parseLength(lengthText);
  const dirty = useMemo(
    () => seconds !== cue.length || JSON.stringify(draft) !== JSON.stringify(cue),
    [draft, cue, seconds],
  );
  const set = (change: Partial<Cue>) => setDraft((current) => ({ ...current, ...change }));
  const fromCommands = holdSeconds(draft.items, info.stillSeconds);
  const valid = seconds !== null && draft.name.trim() !== "" && !pending;

  const save = async () => {
    if (valid && (await onSave({ ...draft, length: seconds }))) onClose();
  };
  const close = () => (dirty || pending ? setAsking(true) : onClose());

  return (
    <Modal
      wide
      title={
        <>
          {t("editor-title", { position })} <span className="muted">{draft.name}</span>
        </>
      }
      onClose={close}
      footer={
        <>
          {pending ? (
            <span className="warn">{t("command-pending")}</span>
          ) : (
            dirty && <span className="warn">{t("editor-unsaved")}</span>
          )}
          <button type="button" onClick={close}>
            {t("action-cancel")}
          </button>
          <button type="button" className="primary" disabled={!dirty || !valid} onClick={() => void save()}>
            {t("action-save")}
          </button>
        </>
      }
    >
      <Tabs
        value={tab}
        onChange={setTab}
        options={[
          { value: "basic", label: t("editor-tab-basic") },
          { value: "commands", label: t("editor-tab-commands", { count: draft.items.length }) },
        ]}
      />
      {/* Hai tab luôn được giữ, để lệnh đang soạn dở không mất khi chuyển qua lại. */}
      <form
        className="editor-basic"
        hidden={tab !== "basic"}
        onSubmit={(event) => {
          event.preventDefault();
          void save();
        }}
      >
        <div className="editor-column">
          <Field label={info.nameColumn || t("plan-col-name")}>
            <input
              data-focus
              maxLength={100}
              value={draft.name}
              onFocus={(e) => e.target.select()}
              onChange={(e) => set({ name: e.target.value })}
            />
          </Field>
          <div className="editor-length">
            <Field
              label={t("plan-col-length")}
              help={
                seconds === null ? (
                  <span className="warn">{t("editor-length-bad")}</span>
                ) : lengthText.trim() === length(seconds) ? (
                  t("editor-length-help")
                ) : (
                  t("editor-length-read", { value: length(seconds) })
                )
              }
            >
              <input
                aria-invalid={seconds === null}
                value={lengthText}
                onChange={(e) => setLengthText(e.target.value)}
                onBlur={() => seconds !== null && setLengthText(length(seconds))}
              />
            </Field>
            {fromCommands !== null && fromCommands !== seconds && (
              <p className="length-hint">
                {t("editor-length-commands", { value: length(fromCommands) })}
                <button type="button" onClick={() => setLengthText(length(fromCommands))}>
                  {t("editor-length-use")}
                </button>
              </p>
            )}
          </div>
          <fieldset className="field">
            <legend>{t("plan-col-after")}</legend>
            <div className="choice">
              {AFTER.map(({ value, Icon }) => (
                <label key={value}>
                  <input
                    type="radio"
                    name="after"
                    checked={draft.after === value}
                    onChange={() => set({ after: value })}
                  />
                  <Icon aria-hidden />
                  {t(`after-${value}`)}
                </label>
              ))}
            </div>
          </fieldset>
          <CueOverlays
            value={draft.overlays}
            overlays={overlays}
            inputs={inputs}
            used={used}
            onChange={(overlays) => set({ overlays })}
          />
          <fieldset className="field">
            <legend>{t("editor-color")}</legend>
            <div className="swatches">
              {[null, ...COLORS].map((color) => {
                const label = color ? t(`color-${color}`) : t("editor-color-none");
                return (
                  <input
                    key={label}
                    type="radio"
                    name="color"
                    title={label}
                    aria-label={label}
                    checked={draft.color === color}
                    style={{ "--cue": color ? `var(--cue-${color})` : "transparent" } as React.CSSProperties}
                    onChange={() => set({ color })}
                  />
                );
              })}
            </div>
          </fieldset>
        </div>
        <div className="editor-column">
          <Field label={t("plan-col-segment")}>
            <textarea rows={2} maxLength={2000} value={draft.segment} onChange={(e) => set({ segment: e.target.value })} />
          </Field>
          <div className="editor-pair">
            <Field label={t("plan-col-location")}>
              <input maxLength={500} value={draft.location} onChange={(e) => set({ location: e.target.value })} />
            </Field>
            <Field label={t("plan-col-recording")}>
              <input maxLength={500} value={draft.recording} onChange={(e) => set({ recording: e.target.value })} />
            </Field>
          </div>
          <Field label={t("plan-col-media")}>
            <textarea rows={1} maxLength={500} value={draft.media} onChange={(e) => set({ media: e.target.value })} />
          </Field>
          <Field label={t("plan-col-notes")}>
            <textarea rows={3} maxLength={2000} value={draft.notes} onChange={(e) => set({ notes: e.target.value })} />
          </Field>
          <Field label={t("plan-col-technicalNotes")}>
            <textarea
              rows={3}
              maxLength={2000}
              value={draft.technicalNotes}
              onChange={(e) => set({ technicalNotes: e.target.value })}
            />
          </Field>
        </div>
        {/* Enter trong một ô sẽ lưu cue. */}
        <button hidden />
      </form>
      <div className="editor-commands" hidden={tab !== "commands"}>
        <Commands
          initial={item}
          items={draft.items}
          onTry={onTry}
          onChange={(items) => set({ items })}
          onPending={setPending}
          info={info}
          inputs={inputs}
          used={used}
        />
      </div>
      {asking && (
        <Modal title={t("editor-discard-title")} onClose={() => setAsking(false)}>
          <p>{pending ? t("command-pending") : t("editor-discard-body")}</p>
          <div className="dialog-actions">
            <button type="button" onClick={onClose}>
              {t("editor-discard")}
            </button>
            <button type="button" className="primary" data-focus onClick={() => setAsking(false)}>
              {t("editor-keep")}
            </button>
          </div>
        </Modal>
      )}
    </Modal>
  );
}

const localId = () => crypto.randomUUID();

function Commands(props: {
  initial: string | null;
  onTry: Props["onTry"];
  items: CueItem[];
  onChange: (items: CueItem[]) => void;
  onPending: (pending: boolean) => void;
  info: ShowInfo;
  inputs: Input[] | null;
  used: InputRef[];
}) {
  const { items, onChange, inputs } = props;
  const [editing, setEditing] = useState(props.initial);
  const [over, setOver] = useState<{ id: string; below: boolean } | null>(null);

  const move = (from: number, to: number) => {
    const next = [...items];
    const [item] = next.splice(from, 1);
    if (item) next.splice(to, 0, item);
    onChange(next);
  };
  const add = (added: CueItem[]) => onChange([...items, ...added.map((item) => ({ ...item, id: localId() }))]);
  const onDragOver = (event: DragEvent, id: string) => {
    if (dragKind(event) !== "cue") return;
    event.preventDefault();
    setOver({ id, below: lowerHalf(event) });
  };

  return (
    <>
      <section className="commands">
        <div className="commands-head">
          <h3>{t("command-list")}</h3>
          <button type="button" onClick={() => add([{ id: "", label: "", type: "lineBreak" }])}>
            <LineBreakIcon aria-hidden />
            {t("command-add-break")}
          </button>
        </div>
        {items.length === 0 && <p className="muted">{t("command-none")}</p>}
        <ol onDragEnd={() => setOver(null)}>
          {items.map((item, index) => {
            const Icon = itemIcon(item);
            const label = itemLabel(item);
            const onAir = item.type === "vmix" && putsOnAir(item.function);
            return (
              <li
                key={item.id}
                aria-current={editing === item.id}
                data-over={over?.id === item.id ? (over.below ? "below" : "above") : undefined}
                onDragOver={(event) => onDragOver(event, item.id)}
                onDrop={(event) => {
                  event.preventDefault();
                  setOver(null);
                  const from = items.findIndex((other) => other.id === dropped(event, "cue"));
                  if (from >= 0) move(from, landing(from, index, lowerHalf(event)));
                }}
              >
                <span
                  className="drag"
                  draggable
                  title={t("command-drag")}
                  onDragStart={(event) => startDrag(event, "cue", item.id)}
                >
                  <DragIcon aria-hidden />
                </span>
                <button
                  type="button"
                  className="command-name"
                  disabled={item.type === "lineBreak"}
                  title={label}
                  onClick={() => setEditing(item.id)}
                >
                  <CommandThumb item={item} />
                  <Icon aria-hidden />
                  <span>{label}</span>
                </button>
                {isMissing(item, inputs) && (
                  <span className="tag warn" title={t("waiting-input-help")}>
                    <WarningIcon aria-hidden />
                    {t("waiting-input")}
                  </span>
                )}
                {onAir && <time>{length((item.holdMs ?? props.info.stillSeconds * 1000) / 1000)}</time>}
                <IconButton label={t("action-move-up")} disabled={index === 0} onClick={() => move(index, index - 1)}>
                  <MoveUpIcon aria-hidden />
                </IconButton>
                <IconButton
                  label={t("action-move-down")}
                  disabled={index === items.length - 1}
                  onClick={() => move(index, index + 1)}
                >
                  <MoveDownIcon aria-hidden />
                </IconButton>
                <IconButton
                  label={t("command-duplicate")}
                  onClick={() => onChange(items.toSpliced(index + 1, 0, { ...item, id: localId() }))}
                >
                  <DuplicateIcon aria-hidden />
                </IconButton>
                <RemoveButton
                  label={t("action-remove")}
                  onRemove={() => {
                    if (editing === item.id) setEditing(null);
                    onChange(items.filter((other) => other.id !== item.id));
                  }}
                />
              </li>
            );
          })}
        </ol>
      </section>
      <CommandBuilder
        key={editing ?? "new"}
        item={items.find((item) => item.id === editing) ?? null}
        info={props.info}
        onTry={props.onTry}
        inputs={inputs}
        used={props.used}
        onPending={props.onPending}
        onCancel={() => setEditing(null)}
        onSubmit={(added) => {
          if (editing === null) return add(added);
          onChange(items.map((item) => (item.id === editing ? { ...added[0]!, id: item.id, kept: item.kept } : item)));
          setEditing(null);
        }}
      />
    </>
  );
}
