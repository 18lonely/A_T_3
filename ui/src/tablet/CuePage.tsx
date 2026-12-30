import { memo, useEffect, useMemo, useRef, useState, type CSSProperties, type MouseEvent } from "react";
import type { CueItem } from "../shared/bindings/CueItem";
import type { PlaybackView } from "../shared/bindings/PlaybackView";
import type { Surface } from "../shared/bindings/Surface";
import type { SurfaceCue } from "../shared/bindings/SurfaceCue";
import { itemIcon } from "../shared/commandIcons";
import { itemLabel, waitsForInput } from "../shared/commands";
import { length } from "../shared/format";
import { t } from "../shared/i18n";
import { ClearIcon, PlayIcon, RestartIcon, SettingsIcon } from "../shared/icons";
import { RunningMark } from "../shared/RunningMark";
import { Tally } from "../shared/tally";
import { CommandThumb } from "../shared/thumbs";
import { IconButton, Segmented, useStored, useTwoStep } from "../shared/ui";
import type { TabletBackend } from "./backend";

/** Giữ lâu hơn mức này là mở menu, không phải bấm nút. */
const LONG_PRESS = 500;
const COLUMNS = ["3", "4", "6", "8"] as const;

interface Props {
  backend: TabletBackend;
  surface: Surface;
  playback: PlaybackView;
  known: ReadonlySet<string> | null;
  blocked: string | null;
  onError: (title: string, error: unknown) => void;
}

/** Trang Cue: mọi nút lệnh của kế hoạch (FR-71, FR-72). */
export function CuePage({ backend, surface, playback, known, blocked, onError }: Props) {
  const [columns, setColumns] = useStored<(typeof COLUMNS)[number]>("columns", "4");
  const [colors, setColors] = useStored<"on" | "off">("cue-colors", "on");
  const [pictures, setPictures] = useStored<"on" | "off">("cue-pictures", "on");
  const [rows, setRows] = useStored<"on" | "off">("cue-rows", "on");
  const [options, setOptions] = useState(false);
  const [held, setHeld] = useState<CueItem | null>(null);
  const failed = useRef(onError);
  failed.current = onError;

  const actions = useMemo(
    () => ({
      fire: (item: CueItem, alt?: "restart" | "playpause") =>
        void backend.fire(item.id, alt).catch((error) => failed.current(t("command-run-failed", { name: itemLabel(item) }), error)),
      hold: (item: CueItem) => setHeld(item),
      playFrom: (cue: SurfaceCue) => void backend.plan("play", { from: cue.id }).catch((error) => failed.current(t("play-failed"), error)),
      jump: (number: number) => void backend.jump(number).catch((error) => failed.current(t("play-failed"), error)),
    }),
    [backend],
  );

  // Bám theo cue đang chạy.
  const list = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (playback.cue) list.current?.querySelector(`[data-cue="${CSS.escape(playback.cue)}"]`)?.scrollIntoView({ block: "nearest", behavior: "smooth" });
  }, [playback.cue]);

  const toggles = [
    ["tablet-colors", colors, setColors],
    ["tablet-pictures", pictures, setPictures],
    ["tablet-rows", rows, setRows],
  ] as const;
  const playing = playback.state !== "idle";
  return (
    <>
      <div className="page-tools">
        <Segmented
          label={t("tablet-columns")}
          value={columns}
          options={COLUMNS.map((value) => ({ value, label: value }))}
          onChange={setColumns}
        />
        <span className="muted">{t("tablet-columns")}</span>
        <button type="button" className="options" aria-expanded={options} onClick={() => setOptions(!options)}>
          <SettingsIcon aria-hidden />
          {t("tablet-display")}
        </button>
        {options &&
          toggles.map(([label, value, set]) => (
            <button key={label} type="button" aria-pressed={value === "on"} onClick={() => set(value === "on" ? "off" : "on")}>
              {t(label)}
            </button>
          ))}
      </div>
      {surface.cues.length === 0 && <p className="empty">{surface.name === null ? t("tablet-no-plan-help") : t("timeline-empty")}</p>}
      <div ref={list} className="cues" data-rows={rows} data-colors={colors} data-pictures={pictures} style={{ "--columns": columns } as CSSProperties}>
        {surface.cues.map((cue, index) => (
          <CueButtons
            key={cue.id}
            cue={cue}
            number={index + 1}
            state={playback.cue === cue.id ? playback.state : null}
            current={playback.cue === cue.id ? playback.item : null}
            playing={playing}
            known={known}
            disabled={blocked !== null}
            pictures={pictures === "on"}
            actions={actions}
          />
        ))}
      </div>
      {held && <HoldMenu item={held} onClose={() => setHeld(null)} onPick={(alt) => actions.fire(held, alt)} />}
    </>
  );
}

interface CueActions {
  fire: (item: CueItem) => void;
  hold: (item: CueItem) => void;
  playFrom: (cue: SurfaceCue) => void;
  jump: (number: number) => void;
}

const CueButtons = memo(function CueButtons(props: {
  cue: SurfaceCue;
  number: number;
  state: PlaybackView["state"] | null;
  current: string | null;
  playing: boolean;
  known: ReadonlySet<string> | null;
  disabled: boolean;
  pictures: boolean;
  actions: CueActions;
}) {
  const { cue, number, state, current, playing, known, disabled, pictures, actions } = props;
  // Đang phát thì nhảy cue là đổi hình ngay, nên phải bấm hai lần (UC-08).
  const { armed, press } = useTwoStep(() => (playing ? actions.jump(number) : actions.playFrom(cue)));
  return (
    <section
      className="cue-block"
      data-cue={cue.id}
      data-running={state ?? undefined}
      style={cue.color ? ({ "--cue": `var(--cue-${cue.color})` } as CSSProperties) : undefined}
    >
      <header>
        {state && <RunningMark label={t("cue-running")} />}
        <b>{number}</b>
        <span>{cue.name}</span>
        <small>
          {length(cue.length)}
          {cue.after !== "continue" && ` · ${t(`after-${cue.after}`)}`}
        </small>
        <button type="button" className={armed ? "armed" : undefined} aria-label={t("play-from", { number })} onClick={press}>
          <PlayIcon aria-hidden />
          {armed && t("switch-again")}
        </button>
      </header>
      {cue.items.map((item) => (
        <FireButton
          key={item.id}
          item={item}
          current={current === item.id}
          missing={waitsForInput(item, known)}
          disabled={disabled}
          pictures={pictures}
          actions={actions}
        />
      ))}
    </section>
  );
});

function FireButton(props: {
  item: CueItem;
  current: boolean;
  missing: boolean;
  disabled: boolean;
  pictures: boolean;
  actions: CueActions;
}) {
  const { item, missing, actions } = props;
  const input = item.type === "vmix" ? item.input : null;
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const start = useRef({ x: 0, y: 0 });
  const long = useRef(false);
  const cancel = () => clearTimeout(timer.current);
  useEffect(() => cancel, []);
  const Icon = itemIcon(item);
  return (
    <button
      type="button"
      className="fire"
      data-current={props.current || undefined}
      data-missing={missing || undefined}
      disabled={props.disabled || missing}
      title={missing ? t("waiting-input-help") : undefined}
      onPointerDown={(event) => {
        long.current = false;
        start.current = { x: event.clientX, y: event.clientY };
        if (!input) return;
        timer.current = setTimeout(() => {
          long.current = true;
          actions.hold(item);
        }, LONG_PRESS);
      }}
      onPointerMove={(event) => {
        // Đang cuộn trang thì không phải là giữ.
        if (Math.hypot(event.clientX - start.current.x, event.clientY - start.current.y) > 10) cancel();
      }}
      onPointerUp={cancel}
      onPointerCancel={cancel}
      onPointerLeave={cancel}
      onContextMenu={(event) => event.preventDefault()}
      onClick={(event) => {
        // Nhấc tay sau khi mở menu cũng tính là một cú chạm.
        if (long.current || event.detail > 1) return;
        actions.fire(item);
      }}
    >
      {props.pictures && <CommandThumb item={item} />}
      <span>
        <Icon aria-hidden />
        {itemLabel(item)}
      </span>
      {missing && <small className="warn">{t("waiting-input")}</small>}
      {input && <Tally input={input} />}
    </button>
  );
}

/** Menu khi nhấn giữ một nút (FR-72). */
function HoldMenu(props: { item: CueItem; onPick: (alt: "restart" | "playpause") => void; onClose: () => void }) {
  const { item, onPick, onClose } = props;
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => dialog.current!.showModal(), []);
  const title = item.type === "vmix" && item.input ? item.input.title || t("input-number", { number: item.input.number }) : itemLabel(item);
  // Menu hiện ngay dưới ngón tay đang giữ. Nhấc ngón đó lên không được tính là chọn, phải chạm
  // mới vào menu.
  const touched = useRef(false);
  const pick = (event: MouseEvent, alt: "restart" | "playpause") => {
    if (event.detail > 0 && !touched.current) return;
    onPick(alt);
    onClose();
  };
  return (
    <dialog
      ref={dialog}
      className="sheet"
      aria-label={title}
      onClose={onClose}
      onPointerDown={(event) => {
        touched.current = true;
        if (event.target === dialog.current) onClose();
      }}
    >
      <header>
        <b>{title}</b>
        <IconButton label={t("action-close")} onClick={onClose}>
          <ClearIcon aria-hidden />
        </IconButton>
      </header>
      <button type="button" onClick={(event) => pick(event, "playpause")}>
        <PlayIcon aria-hidden />
        {t("fn-PlayPause")}
      </button>
      <button type="button" onClick={(event) => pick(event, "restart")}>
        <RestartIcon aria-hidden />
        {t("fn-Restart")}
      </button>
    </dialog>
  );
}
