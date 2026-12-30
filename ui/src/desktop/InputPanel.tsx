import { Fragment, memo, useCallback, useEffect, useMemo, useState, type ReactNode } from "react";
import type { PlanBackend } from "../shared/backend";
import type { CueItem } from "../shared/bindings/CueItem";
import type { Input } from "../shared/bindings/Input";
import type { InputGroup } from "../shared/bindings/InputGroup";
import type { MockInfo } from "../shared/bindings/MockInfo";
import type { VmixState } from "../shared/bindings/VmixState";
import { plainCommand } from "../shared/commands";
import { duration } from "../shared/format";
import { t } from "../shared/i18n";
import {
  AddIcon,
  AudioGroupIcon,
  CameraGroupIcon,
  ClearIcon,
  CutIcon,
  DoneIcon,
  GraphicsGroupIcon,
  GroupIcon,
  MockModeIcon,
  MoreIcon,
  MutedIcon,
  NoPictureIcon,
  OverlayIcon,
  OtherGroupIcon,
  PauseIcon,
  PlayIcon,
  PreviewIcon,
  ProgramIcon,
  RefreshIcon,
  RestartIcon,
  RewindAllIcon,
  SaveIcon,
  SearchIcon,
  SlidesGroupIcon,
  StopIcon,
  UnmutedIcon,
  VideoGroupIcon,
} from "../shared/icons";
import { GROUPS, filterInputs, isClip, kindLabel, remaining } from "../shared/inputs";
import { startDrag } from "./dnd";
import { ListItems, type Scanning } from "./ListItems";
import { MockBanner } from "./Mock";
import { Thumb, useAnyThumb, useThumbCount, useThumbSource } from "../shared/thumbs";
import type { ThumbSize } from "./Timeline";
import { IconButton, Menu, useStored, useTwoStep } from "../shared/ui";

const GROUP_ICONS = {
  camera: CameraGroupIcon,
  video: VideoGroupIcon,
  slides: SlidesGroupIcon,
  graphics: GraphicsGroupIcon,
  audio: AudioGroupIcon,
  other: OtherGroupIcon,
};
const STATE_ICONS = { running: PlayIcon, paused: PauseIcon, completed: StopIcon };

export const THUMB_SIZES: ThumbSize[] = ["small", "medium", "large"];

interface Props {
  backend: PlanBackend;
  vmix: VmixState;
  host: string;
  mock: MockInfo | null;
  stale: boolean;
  /** `null` khi chưa mở kế hoạch, lúc đó input không kéo được. */
  onAdd: ((key: string) => void) | null;
  /** Đã chọn cue để thêm vào. */
  canAdd: boolean;
  /** `pictures` là số ảnh sẽ đi kèm. */
  onSaveMock: (pictures: number) => void;
  onOpenMock: () => void;
  onGoLive: () => void;
  /** Chạy ngay một lệnh. Phải là hàm cố định, để các dòng không vẽ lại. */
  onRun: (item: CueItem) => void;
  onRewind: () => void;
  scanning: Scanning;
}

export function InputPanel(props: Props) {
  const { backend, vmix, mock, stale, onAdd, canAdd, onRun } = props;
  // Mock Mode và lúc mất kết nối thì không gửi được lệnh nào.
  const live = !mock && !stale;
  const control = useMemo(
    () => (live ? (name: string, input: Input) => onRun(plainCommand(name, input)) : null),
    [live, onRun],
  );
  const [size, setSize] = useStored<ThumbSize>("thumb-size-panel", "small");
  const [hint, setHint] = useStored<"show" | "hide">("thumb-hint", "show");
  const source = useThumbSource();
  const pictures = useThumbCount();
  const anyPicture = useAnyThumb();
  const refresh = useMemo(
    () => (mock ? null : (key: string | null) => void backend.refreshThumbs(key)),
    [backend, mock],
  );
  const [query, setQuery] = useState("");
  const [closed, setClosed] = useState<ReadonlySet<InputGroup>>(new Set());
  /** Các Video List đang mở để xem từng mục. */
  const [lists, setLists] = useState<ReadonlySet<string>>(new Set());
  const toggleList = useCallback(
    (key: string) =>
      setLists((old) => {
        const next = new Set(old);
        if (!next.delete(key)) next.add(key);
        return next;
      }),
    [],
  );
  const found = useMemo(() => filterInputs(vmix.inputs, query), [vmix.inputs, query]);
  const searching = query.trim() !== "";

  const toggle = (group: InputGroup) => {
    const next = new Set(closed);
    if (!next.delete(group)) next.add(group);
    setClosed(next);
  };

  return (
    <div className="inputs" data-stale={stale} data-thumbs={anyPicture ? size : undefined}>
      {mock ? (
        <MockBanner mock={mock} onOpen={props.onOpenMock} onGoLive={props.onGoLive} />
      ) : (
        <section className="onair">
          <OnAir kind="program" input={vmix.inputs.find((i) => i.number === vmix.program)} pictures={anyPicture} />
          <OnAir kind="preview" input={vmix.inputs.find((i) => i.number === vmix.preview)} pictures={anyPicture} />
        </section>
      )}
      {source === "missing" && hint === "show" && vmix.inputs.length > 0 && (
        <div className="notice thumb-hint">
          <NoPictureIcon aria-hidden />
          <div>
            <strong>{t("thumbs-missing")}</strong>
            <p>{t("thumbs-missing-help", { host: props.host })}</p>
            <div className="actions">
              <button type="button" onClick={() => refresh?.(null)}>
                <RefreshIcon aria-hidden />
                {t("thumbs-search-again")}
              </button>
              <button type="button" onClick={() => setHint("hide")}>
                {t("thumbs-hide-hint")}
              </button>
            </div>
          </div>
        </div>
      )}

      <div className="toolbar">
        <h2>{t("inputs-title")}</h2>
        <div className="search">
          <SearchIcon aria-hidden />
          <input
            aria-label={t("inputs-search")}
            placeholder={t("inputs-search")}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => e.key === "Escape" && setQuery("")}
          />
          {query && (
            <button
              className="icon-button"
              title={t("inputs-search-clear")}
              aria-label={t("inputs-search-clear")}
              onClick={() => setQuery("")}
            >
              <ClearIcon aria-hidden />
            </button>
          )}
        </div>
        <RewindButton inputs={vmix.inputs} disabled={!live} onRewind={props.onRewind} />
        <button disabled={searching || closed.size === 0} onClick={() => setClosed(new Set())}>
          {t("inputs-expand")}
        </button>
        <button disabled={searching || closed.size === GROUPS.length} onClick={() => setClosed(new Set(GROUPS))}>
          {t("inputs-collapse")}
        </button>
        <Menu label={t("panel-options")} className="icon-button" trigger={<MoreIcon aria-hidden />}>
          <h4>{t("thumbs-size")}</h4>
          {THUMB_SIZES.map((value) => (
            <button key={value} type="button" aria-pressed={size === value} disabled={!anyPicture} onClick={() => setSize(value)}>
              {t(`thumbs-size-${value}`)}
              {size === value && <DoneIcon className="done" aria-hidden />}
            </button>
          ))}
          <button type="button" disabled={!refresh} onClick={() => refresh?.(null)}>
            <RefreshIcon aria-hidden />
            {t("thumbs-refresh-all")}
          </button>
          <hr />
          <button type="button" disabled={mock !== null || stale} onClick={() => props.onSaveMock(pictures)}>
            <SaveIcon aria-hidden />
            {t("mock-save")}
          </button>
          <button type="button" onClick={props.onOpenMock}>
            <MockModeIcon aria-hidden />
            {t("mock-open")}
          </button>
        </Menu>
      </div>

      <div className="list">
        <div className="row head" aria-hidden>
          <span className="number">{t("col-number")}</span>
          <span className="title">{t("col-title")}</span>
          <span className="kind">{t("col-kind")}</span>
          <span className="time">{t("col-duration")}</span>
          <span className="sound">{t("col-audio")}</span>
          <span className="state">{t("col-state")}</span>
        </div>
        {vmix.inputs.length === 0 && (
          <div className="empty">
            <strong>{t("inputs-none")}</strong>
            <p>{t("inputs-none-help")}</p>
          </div>
        )}
        {vmix.inputs.length > 0 && found.length === 0 && (
          <div className="empty">{t("inputs-no-match", { query: query.trim() })}</div>
        )}
        {GROUPS.map((group) => {
          const items = found.filter((i) => i.group === group);
          if (items.length === 0) return null;
          // Khi đang tìm thì luôn mở, để kết quả không bị giấu trong nhóm đã thu.
          const open = searching || !closed.has(group);
          const Icon = GROUP_ICONS[group];
          return (
            <section key={group}>
              <h3>
                <button className="group" aria-expanded={open} disabled={searching} onClick={() => toggle(group)}>
                  <GroupIcon className="chevron" aria-hidden />
                  <Icon aria-hidden />
                  {t(`group-${group}`)}
                  <span className="count">{items.length}</span>
                  {!open && <GroupTally items={items} />}
                </button>
              </h3>
              {open && (
                <ul>
                  {items.map((input) => (
                    <Fragment key={input.key}>
                      <Row
                        input={input}
                        readAt={input.state === "running" && input.durationMs > 0 ? vmix.readAt : 0}
                        open={lists.has(input.key)}
                        onToggle={toggleList}
                        onControl={control}
                        onAdd={onAdd}
                        canAdd={canAdd}
                        pictures={anyPicture}
                        onRefresh={refresh}
                      />
                      {input.items.length > 0 && lists.has(input.key) && (
                        <ListItems
                          input={input}
                          scanning={props.scanning}
                          pictures={anyPicture}
                          onAdd={onAdd}
                          canAdd={canAdd}
                        />
                      )}
                    </Fragment>
                  ))}
                </ul>
              )}
            </section>
          );
        })}
      </div>
    </div>
  );
}

/** Chưa có ảnh nào thì chỉ hiện chữ, để không chừa một khung trống. */
function OnAir({ kind, input, pictures }: { kind: "program" | "preview"; input?: Input; pictures: boolean }) {
  const Icon = kind === "program" ? ProgramIcon : PreviewIcon;
  const KindIcon = input && GROUP_ICONS[input.group];
  return (
    <div className="onair-cell" data-tally={kind} title={t(`tally-${kind}-help`)}>
      {pictures && (
        <span className="onair-screen" title={t("onair-picture-help")}>
          {/* Đổi input thì dựng ảnh mới, để không bao giờ thấy ảnh cũ dưới tên mới. */}
          {input && <Thumb key={input.key} inputKey={input.key} className="onair-picture" fallback={KindIcon && <KindIcon aria-hidden />} />}
          <small>{t("onair-picture")}</small>
        </span>
      )}
      <span className="onair-label">
        <Icon aria-hidden />
        {t(`tally-${kind}`)}
      </span>
      <span className="onair-title">
        {input ? (
          <>
            <b>{input.number}</b> {input.title}
          </>
        ) : (
          t("tally-none")
        )}
      </span>
    </div>
  );
}

/** Nhóm đang thu vẫn phải cho thấy bên trong có nguồn đang lên sóng. */
function GroupTally({ items }: { items: Input[] }) {
  return (["program", "preview"] as const)
    .filter((tally) => items.some((i) => i.tally === tally))
    .map((tally) => (
      <span key={tally} className="tag" data-tally={tally}>
        {t(`tally-${tally}`)}
      </span>
    ));
}

/** Bấm vào ảnh để đọc lại riêng ảnh đó. Ở Mock Mode ảnh chỉ để xem. */
function Picture(props: { input: Input; onRefresh: RowProps["onRefresh"]; children: ReactNode }) {
  const { input, onRefresh } = props;
  if (!onRefresh) return <span className="picture">{props.children}</span>;
  const label = t("thumbs-refresh-one", { title: input.title });
  return (
    <button type="button" className="picture" title={label} aria-label={label} onClick={() => onRefresh(input.key)}>
      {props.children}
      <RefreshIcon className="picture-refresh" aria-hidden />
    </button>
  );
}

/** Đặt mọi video về đầu (FR-33). Có video đang lên sóng thì hỏi lại một lần. */
function RewindButton(props: { inputs: Input[]; disabled: boolean; onRewind: () => void }) {
  const clips = props.inputs.filter(isClip);
  const onAir = clips.some((clip) => clip.tally === "program" && clip.state === "running");
  const { armed, press } = useTwoStep(props.onRewind);
  if (armed && onAir) {
    return (
      <button type="button" className="armed rewind-confirm" onClick={(event) => event.detail < 2 && press()}>
        {t("rewind-confirm")}
      </button>
    );
  }
  return (
    <IconButton
      label={t(clips.length > 0 ? "rewind-videos" : "rewind-none")}
      disabled={props.disabled || clips.length === 0}
      onClick={onAir ? press : props.onRewind}
    >
      <RewindAllIcon aria-hidden />
    </IconButton>
  );
}

/** Đếm ngược thời gian còn lại. Mỗi clip tự hẹn giờ, nên cả bảng không phải vẽ lại mỗi giây. */
function Remaining({ input, readAt }: { input: Input; readAt: number }) {
  const [, tick] = useState(0);
  const left = remaining(input, readAt, Date.now());
  useEffect(() => {
    if (input.state !== "running" || !left) return;
    const timer = setTimeout(() => tick((n) => n + 1), (left % 1000 || 1000) + 5);
    return () => clearTimeout(timer);
  });
  if (left === null) return null;
  return <span className="left">{t("input-left", { time: duration(Math.ceil(left / 1000) * 1000) })}</span>;
}

/** Điều khiển nhanh một input (FR-22). Bấm đúp hay giữ Enter cũng chỉ gửi một lệnh. */
function Controls({ input, onControl }: Pick<RowProps, "input" | "onControl">) {
  const running = input.state === "running";
  const buttons = [
    { name: "PreviewInput", label: "input-to-preview", Icon: PreviewIcon },
    { name: "Cut", label: "input-cut", Icon: CutIcon },
    { name: "Restart", label: "input-restart", Icon: RestartIcon },
    running
      ? { name: "Pause", label: "input-pause", Icon: PauseIcon }
      : { name: "Play", label: "input-play", Icon: PlayIcon },
  ];
  return (
    <span
      className="controls"
      // Không giữ focus, để phím tắt vMix ngay sau đó không bấm lại nút này. Cũng không kéo cả dòng.
      onMouseDown={(event) => event.preventDefault()}
      onKeyDown={(event) => event.repeat && event.preventDefault()}
    >
      {buttons.map(({ name, label, Icon }, index) => (
        <IconButton
          key={index}
          data-control={name}
          label={t(label, { title: input.title })}
          disabled={!onControl}
          onClick={(event) => event.detail < 2 && onControl?.(name, input)}
        >
          <Icon aria-hidden />
        </IconButton>
      ))}
    </span>
  );
}

interface RowProps {
  input: Input;
  /** Lúc lõi đọc vị trí phát, 0 khi clip không chạy. */
  readAt: number;
  /** Đang mở danh sách mục, chỉ với Video List. */
  open: boolean;
  onToggle: (key: string) => void;
  /** `null` khi không gửi được lệnh. */
  onControl: ((name: string, input: Input) => void) | null;
  onAdd: Props["onAdd"];
  canAdd: boolean;
  /** Chưa có ảnh nào thì không chừa chỗ cho ảnh. */
  pictures: boolean;
  onRefresh: ((key: string) => void) | null;
}

const Row = memo(
  function Row({ input, readAt, open, onToggle, onControl, onAdd, canAdd, pictures, onRefresh }: RowProps) {
    const KindIcon = GROUP_ICONS[input.group];
    const StateIcon = STATE_ICONS[input.state];
    const AudioIcon = input.muted ? MutedIcon : UnmutedIcon;
    const audio = t(input.muted ? "audio-off" : "audio-on");
    return (
      <li
        className="row"
        data-tally={input.tally}
        draggable={onAdd !== null}
        title={onAdd ? t("input-drag") : undefined}
        onDragStart={(event) => startDrag(event, "input", input.key)}
      >
        <span className="number">{input.number}</span>
        {pictures && (
          <Picture input={input} onRefresh={onRefresh}>
            <Thumb inputKey={input.key} fallback={<KindIcon aria-hidden />} />
          </Picture>
        )}
        <span className="title">
          <span className="name" title={input.title}>
            {input.title}
          </span>
          {input.items.length > 0 && (
            <button
              type="button"
              className="tag list-toggle"
              aria-expanded={open}
              aria-label={t(open ? "list-close" : "list-open", { title: input.title })}
              title={t(open ? "list-close" : "list-open", { title: input.title })}
              onClick={() => onToggle(input.key)}
            >
              <GroupIcon className="chevron" aria-hidden />
              <span>{t("list-count", { count: input.items.length })}</span>
            </button>
          )}
          {input.tally !== "off" && (
            <span className="tag" data-tally={input.tally} title={t(`tally-${input.tally}-help`)}>
              {input.tally === "program" ? <ProgramIcon aria-hidden /> : <PreviewIcon aria-hidden />}
              <span>{t(`tally-${input.tally}`)}</span>
            </span>
          )}
          {input.overlays.map((channel) => (
            <span className="tag" key={channel} title={t("overlay-on", { channel })}>
              <OverlayIcon role="img" aria-label={t("overlay-on", { channel })} aria-hidden={false} />
              {channel}
            </span>
          ))}
        </span>
        <span className="kind muted">{kindLabel(input.kind)}</span>
        <span className="time">{input.durationMs > 0 && duration(input.durationMs)}</span>
        <span className="sound">
          {input.muted !== null && (
            <span className="audio" data-muted={input.muted} title={audio}>
              <AudioIcon role="img" aria-label={audio} aria-hidden={false} />
            </span>
          )}
        </span>
        <span className="state" data-state={input.state} title={t(`state-${input.state}`)}>
          <StateIcon aria-hidden />
          <span className="state-name">{t(`state-${input.state}`)}</span>
          <Remaining input={input} readAt={readAt} />
        </span>
        <Controls input={input} onControl={onControl} />
        {onAdd && (
          <IconButton
            className="add"
            label={canAdd ? t("input-add", { title: input.title }) : t("input-add-none")}
            disabled={!canAdd}
            onClick={() => onAdd(input.key)}
          >
            <AddIcon aria-hidden />
          </IconButton>
        )}
      </li>
    );
  },
  // Mỗi lần cập nhật là một đối tượng mới từ lõi, nên so theo nội dung để chỉ vẽ lại dòng vừa đổi.
  (a, b) =>
    a.readAt === b.readAt &&
    a.open === b.open &&
    a.onToggle === b.onToggle &&
    a.onControl === b.onControl &&
    a.onAdd === b.onAdd &&
    a.canAdd === b.canAdd &&
    a.pictures === b.pictures &&
    a.onRefresh === b.onRefresh &&
    JSON.stringify(a.input) === JSON.stringify(b.input),
);
