import { memo, useEffect, useMemo, useRef, useState, type CSSProperties, type DragEvent } from "react";
import type { AfterCue } from "../shared/bindings/AfterCue";
import type { Cue } from "../shared/bindings/Cue";
import type { CueItem } from "../shared/bindings/CueItem";
import type { PlaybackView } from "../shared/bindings/PlaybackView";
import type { PlanView } from "../shared/bindings/PlanView";
import type { ShowOverlay } from "../shared/bindings/ShowOverlay";
import { itemIcon } from "../shared/commandIcons";
import { itemLabel, waitsForInput } from "../shared/commands";
import { dayClock, length, parseLength } from "../shared/format";
import { has, t } from "../shared/i18n";
import { cueOverlayLabel, overlayWarning } from "../shared/overlays";
import {
  AddIcon,
  ContinueIcon,
  DoneIcon,
  DragIcon,
  DuplicateIcon,
  DurationIcon,
  EditIcon,
  LoopIcon,
  ManualIcon,
  MoreIcon,
  MoveBottomIcon,
  MoveDownIcon,
  MoveTopIcon,
  MoveUpIcon,
  OverlayIcon,
  PlayIcon,
  WaitGoIcon,
  WarningIcon,
} from "../shared/icons";
import { dragKind, dropped, landing, lowerHalf, startDrag } from "./dnd";
import { RunningMark } from "../shared/RunningMark";
import { Tally } from "../shared/tally";
import { CommandThumb } from "../shared/thumbs";
import { ContextMenu, Menu, MenuDelete } from "../shared/ui";

export type ThumbSize = "small" | "medium" | "large";

type CellName = "length" | "name" | "segment" | OptionalColumn | "notes" | "technicalNotes";
type CellProblem = "editor-length-bad" | "edit-nameEmpty";
export type CuePatch = Partial<Pick<Cue, CellName>>;

export interface TimelineActions {
  select(id: string): void;
  edit(id: string): void;
  move(id: string, to: number): void;
  setAfter(cue: Cue, after: AfterCue): void;
  patch(id: string, change: CuePatch): void;
  /** Nói vì sao chữ vừa gõ vào ô không dùng được. */
  reject(problem: CellProblem): void;
  insert(at: number): void;
  duplicate(cue: Cue, at: number): void;
  remove(cue: Cue): void;
  lengthFromCommands(id: string): void;
  /** Bắt đầu, hoặc nhảy tới cue này nếu đang phát. */
  playFrom(id: string): void;
  /** Thả input vào cue, hoặc vào khoảng trống để tạo cue mới. */
  dropInput(key: string, cue: Cue | null): void;
  /** Chạy ngay một lệnh. Trả về `false` nếu không chạy được, lý do đã báo riêng. */
  run(item: CueItem): Promise<boolean>;
  editItem(cueId: string, itemId: string): void;
  setItems(cue: Cue, items: CueItem[]): void;
}

/** Độ dài tối đa, giống hộp thoại sửa cue. */
const MAX_TEXT: Record<Exclude<CellName, "length">, number> = {
  name: 100,
  segment: 2000,
  location: 500,
  media: 500,
  recording: 500,
  notes: 2000,
  technicalNotes: 2000,
};

/** Ô chữ nằm dưới chuột. Nút lệnh và nhãn overlay trong cột Phân đoạn không tính. */
function cellAt(event: React.MouseEvent): CellName | undefined {
  const target = event.target as HTMLElement;
  if (target.closest(".item, .item-text")) return undefined;
  return target.closest<HTMLElement>("[data-cell]")?.dataset.cell as CellName | undefined;
}

/** Bấm lại cùng một nút trong khoảng này là bấm đúp, không chạy hai lần. */
const DOUBLE_PRESS = 300;

export const AFTER: { value: AfterCue; Icon: typeof WaitGoIcon }[] = [
  { value: "continue", Icon: ContinueIcon },
  { value: "waitGo", Icon: WaitGoIcon },
  { value: "loopUntilGo", Icon: LoopIcon },
];

const OPTIONAL = ["location", "media", "recording"] as const;
type OptionalColumn = (typeof OPTIONAL)[number];

const START = "48px 76px 64px minmax(120px, 1fr)";
const LIST_COLUMNS = `${START} minmax(200px, 3fr) 32px`;
const tableColumns = (extra: number) =>
  `${START} minmax(200px, 2.4fr) ${"minmax(90px, 0.8fr) ".repeat(extra)}minmax(110px, 1fr) 32px`;

interface Props {
  view: PlanView;
  layout: "table" | "list";
  thumbs: ThumbSize;
  selected: string | null;
  /** Khóa và số của các input vMix đang có. `null` khi chưa nối, lúc đó không báo thiếu. */
  known: ReadonlySet<string> | null;
  playback: PlaybackView;
  actions: TimelineActions;
}

export const Timeline = memo(function Timeline({ view, layout, thumbs, selected, known, playback, actions }: Props) {
  const plan = view.plan!;
  const [over, setOver] = useState<{ index: number; below: boolean; input: boolean } | null>(null);
  const list = useRef<HTMLOListElement>(null);
  const count = plan.cues.length;

  // Cột không cue nào dùng tới thì ẩn, dành chỗ cho phần có nội dung.
  const used = OPTIONAL.filter((column) => plan.cues.some((cue) => cue[column])).join(" ");
  const columns = useMemo(() => used.split(" ").filter(Boolean) as OptionalColumn[], [used]);

  // Cue vừa thêm hoặc vừa di chuyển phải nằm trong tầm nhìn.
  useEffect(() => {
    if (selected) document.getElementById(`cue-${selected}`)?.scrollIntoView({ block: "nearest" });
  }, [selected, view.revision]);

  const locked = playback.state !== "idle";
  // Giữ nguyên đối tượng khi nội dung không đổi, để mỗi nhịp phát không vẽ lại cả kế hoạch.
  const problemsText = JSON.stringify(playback.problems);
  const problems = useMemo(() => JSON.parse(problemsText) as Problems, [problemsText]);

  // Bám theo: cue vừa vào chạy lên đầu khung. Người dùng tự cuộn thì để yên tới cue kế (FR-09).
  useEffect(() => {
    if (playback.cue) document.getElementById(`cue-${playback.cue}`)?.scrollIntoView({ block: "start", behavior: "smooth" });
  }, [playback.cue]);

  const onDragOver = (event: DragEvent, index: number) => {
    const kind = dragKind(event);
    if (!kind || (locked && (kind === "cue" || index >= count))) return;
    event.preventDefault();
    event.stopPropagation();
    const next = { index, below: lowerHalf(event), input: kind === "input" };
    if (over?.index !== index || over.below !== next.below || over.input !== next.input) setOver(next);
  };
  const onDrop = (event: DragEvent, index: number) => {
    const kind = dragKind(event);
    if (!kind) return;
    event.preventDefault();
    event.stopPropagation();
    setOver(null);
    const id = dropped(event, kind);
    if (kind === "input") return actions.dropInput(id, plan.cues[index] ?? null);
    const from = plan.cues.findIndex((cue) => cue.id === id);
    const to = index >= count ? count - 1 : landing(from, index, lowerHalf(event));
    if (from >= 0 && to !== from) actions.move(id, to);
  };

  // Kế hoạch lớn có cả nghìn nút lệnh, nên chuột được xử lý một chỗ ở đây.
  const [menu, setMenu] = useState<{ cue: string; item: string; x: number; y: number } | null>(null);
  const pressed = useRef({ id: "", at: -Infinity });
  const itemAt = (event: React.MouseEvent) => {
    const element = (event.target as HTMLElement).closest<HTMLElement>("[data-item]");
    const row = element?.closest<HTMLElement>("[data-cue]");
    const cue = row && plan.cues.find((c) => c.id === row.dataset.cue);
    const item = cue && cue.items.find((i) => i.id === element!.dataset.item);
    return item && { element: element!, cue, item, runs: element!.tagName === "BUTTON" };
  };
  /** Chạy lệnh thì không đổi cue đang chọn và không mở trình sửa. */
  const onItemClick = async (event: React.MouseEvent) => {
    const target = itemAt(event);
    if (!target?.runs) return;
    event.stopPropagation();
    const { element, item } = target;
    const again = pressed.current.id === item.id && event.timeStamp - pressed.current.at < DOUBLE_PRESS;
    if (again) return;
    pressed.current = { id: item.id, at: event.timeStamp };
    if (await actions.run(item)) {
      element.animate([{ background: "var(--accent)", color: "var(--on-accent)" }, {}], 500);
    }
  };
  const onItemMenu = (event: React.MouseEvent) => {
    const target = itemAt(event);
    if (!target) return;
    event.preventDefault();
    setMenu({ cue: target.cue.id, item: target.item.id, x: event.clientX, y: event.clientY });
  };
  const menuCue = menu && plan.cues.find((cue) => cue.id === menu.cue);
  const menuIndex = menuCue ? menuCue.items.findIndex((item) => item.id === menu.item) : -1;
  const menuItem = menuCue?.items[menuIndex];

  const onKeyDown = (event: React.KeyboardEvent) => {
    // Giữ Enter trên một nút lệnh thì chỉ chạy một lần.
    if (event.repeat && (event.target as HTMLElement).dataset.item !== undefined) event.preventDefault();
    if ((event.target as HTMLElement).dataset.cue === undefined) return;
    const index = plan.cues.findIndex((cue) => cue.id === (event.target as HTMLElement).dataset.cue);
    const cue = plan.cues[index];
    const step = { ArrowDown: 1, ArrowUp: -1 }[event.key];
    if (!cue) return;
    // Ctrl+Enter là Cut của vMix.
    if (event.key === "Enter" && !event.ctrlKey) {
      actions.edit(cue.id);
    } else if (step && event.altKey) {
      if (plan.cues[index + step]) actions.move(cue.id, index + step);
    } else if (step) {
      const next = plan.cues[index + step];
      if (next) {
        actions.select(next.id);
        document.getElementById(`cue-${next.id}`)?.focus();
      }
    } else return;
    event.preventDefault();
  };

  return (
    <div
      className="timeline"
      data-layout={layout}
      // Chế độ danh sách giữ mỗi cue một dòng, nên ảnh luôn ở cỡ nhỏ.
      data-thumbs={layout === "list" ? "small" : thumbs}
      style={{ "--columns": layout === "table" ? tableColumns(columns.length) : LIST_COLUMNS } as CSSProperties}
      onDragOver={(event) => onDragOver(event, count)}
      onDragLeave={(event) => !event.currentTarget.contains(event.relatedTarget as Node) && setOver(null)}
      onDrop={(event) => onDrop(event, count)}
      onKeyDown={onKeyDown}
      onClickCapture={(event) => void onItemClick(event)}
      onDoubleClickCapture={(event) => itemAt(event)?.runs && event.stopPropagation()}
      // Bấm chuột không giữ focus lại trên nút, để Enter sau đó không chạy lệnh lần nữa.
      onMouseDownCapture={(event) => itemAt(event)?.runs && event.preventDefault()}
      onContextMenu={onItemMenu}
    >
      {menuCue && menuItem && (
        <ContextMenu
          key={`${menu.item} ${menu.x} ${menu.y}`}
          x={menu.x}
          y={menu.y}
          label={itemLabel(menuItem)}
          onClose={() => setMenu(null)}
        >
          <h4>{itemLabel(menuItem)}</h4>
          {menuItem.type !== "text" && (
            <button type="button" onClick={() => void actions.run(menuItem)}>
              <ManualIcon aria-hidden />
              {t("command-run")}
            </button>
          )}
          <button type="button" onClick={() => actions.editItem(menuCue.id, menuItem.id)}>
            <EditIcon aria-hidden />
            {t("command-edit")}
          </button>
          <button
            type="button"
            onClick={() =>
              actions.setItems(
                menuCue,
                menuCue.items.toSpliced(menuIndex + 1, 0, { ...menuItem, id: crypto.randomUUID() }),
              )
            }
          >
            <DuplicateIcon aria-hidden />
            {t("command-duplicate")}
          </button>
          <hr />
          <MenuDelete
            label={t("command-delete")}
            onDelete={() => actions.setItems(menuCue, menuCue.items.toSpliced(menuIndex, 1))}
          />
        </ContextMenu>
      )}
      {count > 0 && (
        <div className="cue cue-head" aria-hidden>
          <span className="cue-position">{t("plan-col-position")}</span>
          <span>{t(layout === "table" ? "plan-col-clock" : "plan-col-start")}</span>
          <span className="cue-length">{t("plan-col-length")}</span>
          <span>{plan.info.nameColumn || t("plan-col-name")}</span>
          <span>{t("plan-col-segment")}</span>
          {layout === "table" && columns.map((column) => <span key={column}>{t(`plan-col-${column}`)}</span>)}
          {layout === "table" && <span>{t("plan-col-notes")}</span>}
          <span />
        </div>
      )}
      <ol ref={list} aria-label={t("timeline-label")} onDragEnd={() => setOver(null)}>
        {plan.cues.map((cue, index) => (
          <li
            key={cue.id}
            data-over={over?.index === index ? (over.input ? "input" : over.below ? "below" : "above") : undefined}
            onDragOver={(event) => onDragOver(event, index)}
            onDrop={(event) => onDrop(event, index)}
          >
            <Row
              cue={cue}
              index={index}
              last={index === count - 1}
              start={view.timing[index]?.start ?? 0}
              end={view.timing[index]?.end ?? 0}
              selected={cue.id === selected}
              columns={layout === "table" ? columns : null}
              known={known}
              show={plan.overlays.channels}
              locked={locked}
              running={playback.cue === cue.id ? playback.state : null}
              item={playback.cue === cue.id ? playback.item : null}
              problems={problems}
              actions={actions}
            />
          </li>
        ))}
      </ol>
      {count === 0 && (
        <div className="empty">
          <strong>{t("timeline-empty")}</strong>
          <p>{t("timeline-empty-help")}</p>
          <button type="button" className="primary" onClick={() => actions.insert(0)}>
            <AddIcon aria-hidden />
            {t("timeline-add")}
          </button>
        </div>
      )}
      {over?.index === count && <div className="drop-end" />}
    </div>
  );
});

interface RowProps {
  cue: Cue;
  index: number;
  last: boolean;
  start: number;
  end: number;
  selected: boolean;
  /** `null` ở chế độ danh sách. */
  columns: OptionalColumn[] | null;
  known: ReadonlySet<string> | null;
  /** Overlay chương trình, để biết overlay của cue có hiện được hay không. */
  show: ShowOverlay[];
  /** Đang phát nên không đổi thứ tự được (BR-07). */
  locked: boolean;
  /** Trạng thái phát nếu đây là cue đang chạy. */
  running: PlaybackView["state"] | null;
  /** Lệnh vừa chạy của cue này. */
  item: string | null;
  problems: Problems;
  actions: TimelineActions;
}

const Row = memo(function Row(props: RowProps) {
  const { cue, index, last, start, end, selected, columns, known, locked, running, actions } = props;
  const position = index + 1;
  const [editing, setEditing] = useState<CellName | null>(null);

  /** Trả về lý do nếu chữ vừa gõ không dùng được. */
  const save = (cell: CellName, text: string): CellProblem | null => {
    if (cell === "length") {
      const seconds = parseLength(text);
      if (seconds === null) return "editor-length-bad";
      if (seconds !== cue.length) actions.patch(cue.id, { length: seconds });
      return null;
    }
    if (cell === "name" && text.trim() === "") return "edit-nameEmpty";
    if (text !== cue[cell]) actions.patch(cue.id, { [cell]: text });
    return null;
  };
  /** `step` là số ô cần đi tiếp, 0 là trở về dòng cue, `null` là người dùng đã bấm sang chỗ khác. */
  const leave = (cell: CellName, step: number | null) => {
    const cells: CellName[] = ["length", "name", "segment", ...(columns ? [...columns, "notes", "technicalNotes"] as const : [])];
    const next = step ? cells[cells.indexOf(cell) + step] : undefined;
    setEditing(next ?? null);
    if (step !== null && !next) document.getElementById(`cue-${cue.id}`)?.focus({ preventScroll: true });
  };
  const input = (cell: CellName) =>
    editing === cell && (
      <CellInput
        key={cell}
        label={t(`plan-col-${cell}`)}
        initial={cell === "length" ? length(cue.length) : cue[cell]}
        max={cell === "length" ? 12 : MAX_TEXT[cell]}
        multiline={cell !== "length" && cell !== "name"}
        onSave={(text) => save(cell, text)}
        onReject={actions.reject}
        onLeave={(step) => leave(cell, step)}
      />
    );
  return (
    <>
      <div
        id={`cue-${cue.id}`}
        className="cue"
        tabIndex={0}
        data-cue={cue.id}
        aria-current={selected}
        data-running={running ?? undefined}
        aria-label={`${position}. ${cue.name}`}
        style={{ "--cue": cue.color ? `var(--cue-${cue.color})` : "transparent" } as CSSProperties}
        // Lần bấm đầu chỉ chọn cue, để bấm chọn rồi nhấn G hay P không gõ nhầm chữ vào ô.
        onClick={(event) => {
          const cell = selected && cellAt(event);
          if (cell) setEditing(cell);
          actions.select(cue.id);
        }}
        onDoubleClick={(event) => !cellAt(event) && actions.edit(cue.id)}
      >
        <span className="cue-position">
          <span
            className="drag"
            draggable={!locked}
            title={locked ? t("cue-order-locked") : t("cue-drag", { position })}
            onDragStart={(event) => startDrag(event, "cue", cue.id)}
          >
            {running ? <RunningMark label={t("cue-running")} /> : <DragIcon aria-hidden />}
          </span>
          {position}
        </span>
        <span className="cue-time">
          <Clock seconds={start} />
          <small>
            <Clock seconds={end} />
          </small>
        </span>
        <span className="cue-length" data-cell="length">
          {input("length") || length(cue.length)}
        </span>
        <span className="cue-name" data-cell="name">
          {input("name") || cue.name}
        </span>
        <div className="cue-segment" data-cell="segment">
          {input("segment") || (cue.segment && <p>{cue.segment}</p>)}
          <Items cue={cue} known={known} show={props.show} current={props.item} problems={props.problems} />
        </div>
        {columns?.map((column) => (
          <span key={column} className="cue-text" data-cell={column}>
            {input(column) || cue[column]}
          </span>
        ))}
        {columns && (
          <span className="cue-text" data-cell="notes">
            {input("notes") || cue.notes}
            {(cue.technicalNotes || editing === "technicalNotes") && (
              <em data-cell="technicalNotes">{input("technicalNotes") || cue.technicalNotes}</em>
            )}
          </span>
        )}
        <Menu label={t("cue-menu", { position })} className="icon-button" trigger={<MoreIcon aria-hidden />}>
          <button type="button" onClick={() => actions.playFrom(cue.id)}>
            <PlayIcon aria-hidden />
            {t("cue-play-from")}
          </button>
          <button type="button" onClick={() => actions.edit(cue.id)}>
            <EditIcon aria-hidden />
            {t("cue-edit")}
          </button>
          <button type="button" onClick={() => actions.lengthFromCommands(cue.id)}>
            <DurationIcon aria-hidden />
            {t("cue-length-from-commands")}
          </button>
          <h4>{t("plan-col-after")}</h4>
          {AFTER.map(({ value, Icon }) => (
            <button key={value} type="button" aria-pressed={cue.after === value} onClick={() => actions.setAfter(cue, value)}>
              <Icon aria-hidden />
              {t(`after-${value}`)}
              {cue.after === value && <DoneIcon className="done" aria-hidden />}
            </button>
          ))}
          <hr />
          {locked && <h4>{t("cue-order-locked")}</h4>}
          <button type="button" disabled={locked || index === 0} onClick={() => actions.move(cue.id, index - 1)}>
            <MoveUpIcon aria-hidden />
            {t("action-move-up")}
          </button>
          <button type="button" disabled={locked || last} onClick={() => actions.move(cue.id, index + 1)}>
            <MoveDownIcon aria-hidden />
            {t("action-move-down")}
          </button>
          <button type="button" disabled={locked || index === 0} onClick={() => actions.move(cue.id, 0)}>
            <MoveTopIcon aria-hidden />
            {t("cue-to-top")}
          </button>
          <button type="button" disabled={locked || last} onClick={() => actions.move(cue.id, Number.MAX_SAFE_INTEGER)}>
            <MoveBottomIcon aria-hidden />
            {t("cue-to-bottom")}
          </button>
          <hr />
          <button type="button" disabled={locked} onClick={() => actions.insert(index)}>
            <AddIcon aria-hidden />
            {t("cue-insert-before")}
          </button>
          <button type="button" disabled={locked} onClick={() => actions.insert(index + 1)}>
            <AddIcon aria-hidden />
            {t("cue-insert-after")}
          </button>
          <button type="button" disabled={locked} onClick={() => actions.duplicate(cue, index + 1)}>
            <DuplicateIcon aria-hidden />
            {t("cue-duplicate")}
          </button>
          {!locked && (
            <>
              <hr />
              <MenuDelete label={t("cue-delete")} onDelete={() => actions.remove(cue)} />
            </>
          )}
        </Menu>
      </div>
      {cue.after !== "continue" && (
        <AfterStrip after={cue.after} waiting={running === "holding" || running === "looping"} />
      )}
    </>
  );
});

/** Ô nhập ngay trên bảng. Enter hoặc bấm ra ngoài là lưu, Esc là hủy, Tab lưu rồi sang ô kế. */
function CellInput(props: {
  label: string;
  initial: string;
  max: number;
  multiline: boolean;
  onSave: (text: string) => CellProblem | null;
  onReject: (problem: CellProblem) => void;
  onLeave: (step: number | null) => void;
}) {
  const [text, setText] = useState(props.initial);
  const [bad, setBad] = useState(false);
  // Đóng ô bằng phím cũng làm ô mất con trỏ, nhưng chỉ được lưu một lần.
  const closed = useRef(false);
  const leave = (step: number | null) => {
    if (closed.current) return;
    const problem = props.onSave(text);
    if (problem) {
      props.onReject(problem);
      setBad(true);
      // Còn con trỏ trong ô thì để người dùng sửa tiếp. Đã bấm đi chỗ khác thì giữ giá trị cũ.
      if (step !== null) return;
    }
    closed.current = true;
    props.onLeave(step);
  };
  const field = {
    className: "cell-input",
    "aria-label": props.label,
    "aria-invalid": bad,
    autoFocus: true,
    maxLength: props.max,
    value: text,
    onChange: (event: React.ChangeEvent<HTMLInputElement | HTMLTextAreaElement>) => {
      setText(event.target.value);
      setBad(false);
    },
    onBlur: () => leave(null),
    onKeyDown: (event: React.KeyboardEvent) => {
      if (event.nativeEvent.isComposing) return;
      if (event.key === "Escape") {
        closed.current = true;
        props.onLeave(0);
      } else if (event.key === "Tab") leave(event.shiftKey ? -1 : 1);
      else if (event.key === "Enter" && !event.ctrlKey && !(props.multiline && event.shiftKey)) leave(0);
      else return;
      event.preventDefault();
    },
  };
  return props.multiline ? (
    <textarea rows={1} {...field} onFocus={(event) => event.target.setSelectionRange(text.length, text.length)} />
  ) : (
    <input {...field} onFocus={(event) => event.target.select()} />
  );
}

function Clock({ seconds }: { seconds: number }) {
  return (
    <>
      {dayClock(seconds)}
      {seconds >= 86_400 && <sup>{t("next-day")}</sup>}
    </>
  );
}

function AfterStrip({ after, waiting }: { after: AfterCue; waiting: boolean }) {
  const { Icon } = AFTER.find((a) => a.value === after)!;
  return (
    <div className="after" data-after={after} data-waiting={waiting}>
      <span>
        <Icon aria-hidden />
        {t(waiting && after === "waitGo" ? "play-hold" : `after-${after}`)}
      </span>
    </div>
  );
}

type Problems = PlaybackView["problems"];

function Items(props: {
  cue: Cue;
  known: ReadonlySet<string> | null;
  show: ShowOverlay[];
  current: string | null;
  problems: Problems;
}) {
  const { known, show, current, problems } = props;
  const { items, overlays } = props.cue;
  if (items.length === 0 && overlays.length === 0) return null;
  // Tính một lần cho cả cue, vì kế hoạch lớn có hàng nghìn nút.
  const help = t("command-press-help");
  return (
    <div className="items">
      {overlays.map((overlay) => {
        const label = cueOverlayLabel(overlay, show);
        const warning = overlayWarning(overlay, show, known);
        const why = warning && t(`cue-overlay-${warning}`, { number: overlay.channel });
        return (
          <span
            key={`overlay-${overlay.channel}`}
            className="item item-overlay"
            data-missing={warning !== null}
            title={why ? `${label}\n${why}` : `${label}\n${t("cue-overlay-help")}`}
          >
            <OverlayIcon aria-hidden />
            <span>{label}</span>
            {warning && (
              <b>
                <WarningIcon aria-hidden />
                {t(warning === "missing" ? "waiting-input" : "cue-overlay-hidden")}
              </b>
            )}
          </span>
        );
      })}
      {items.map((item) => {
        if (item.type === "lineBreak") return <i key={item.id} className="break" />;
        const label = itemLabel(item);
        if (item.type === "text") {
          return (
            <span key={item.id} className="item-text" data-item={item.id}>
              {label}
            </span>
          );
        }
        const Icon = itemIcon(item);
        const missing = waitsForInput(item, known);
        const problem = missing ? undefined : problems[item.id];
        const why = problem && [t(`outcome-${problem.outcome}`), problem.detail].filter(Boolean).join(" ");
        return (
          <button
            type="button"
            key={item.id}
            data-item={item.id}
            className={item.type === "vmix" && item.asText ? "item item-link" : "item"}
            data-missing={missing}
            data-current={item.id === current || undefined}
            data-problem={problem?.outcome}
            title={missing ? t("waiting-input-help") : `${label}\n${why ?? help}`}
          >
            {item.type === "vmix" && item.input && !item.asText && <CommandThumb item={item} />}
            <Icon aria-hidden />
            <span>{label}</span>
            {missing && (
              <b>
                <WarningIcon aria-hidden />
                {t("waiting-input")}
              </b>
            )}
            {problem && (
              <b>
                <WarningIcon aria-hidden />
                {t(has(`problem-${problem.outcome}`) ? `problem-${problem.outcome}` : "problem-failed")}
              </b>
            )}
            {item.type === "vmix" && item.input && <Tally input={item.input} />}
          </button>
        );
      })}
    </div>
  );
}
