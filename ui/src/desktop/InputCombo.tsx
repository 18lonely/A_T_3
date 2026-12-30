import { useId, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import type { Input } from "../shared/bindings/Input";
import type { InputRef } from "../shared/bindings/InputRef";
import { findInput } from "../shared/commands";
import { t } from "../shared/i18n";
import { GROUP_ICONS, MenuOpenIcon } from "../shared/icons";
import { inputOptions, refId, refLabel, searchRefs } from "../shared/overlays";
import { Thumb, useAnyThumb } from "../shared/thumbs";

export interface Sources {
  inputs: Input[] | null;
  /** Input đã dùng trong kế hoạch, để vẫn chọn được khi chưa nối vMix. */
  used: InputRef[];
}

/** Ô chọn input có tìm kiếm. Đang đứng ở ô mà gõ chữ là mở danh sách và tìm luôn. */
export function InputCombo(
  props: Sources & {
    label: string;
    value: InputRef | null;
    /** Chữ của lựa chọn trống. Không có thì bắt buộc phải chọn một input. */
    empty?: string;
    /** Thay cho tên input đang chọn. */
    trigger?: ReactNode;
    onChange: (ref: InputRef | null) => void;
  },
) {
  const { value } = props;
  const id = useId();
  const button = useRef<HTMLButtonElement>(null);
  const popover = useRef<HTMLDivElement>(null);
  const [open, setOpen] = useState(false);
  const [first, setFirst] = useState("");
  const reset = () => {
    setOpen(false);
    setFirst("");
  };
  const close = () => {
    popover.current!.hidePopover();
    // Đóng rồi gõ mở lại ngay thì trình duyệt gộp hai sự kiện `toggle` làm một, nên không đợi nó.
    reset();
    // Trình duyệt không tự trả con trỏ về nút khi danh sách nằm trong một bảng khác đang mở.
    button.current!.focus();
  };
  return (
    <>
      <button
        ref={button}
        type="button"
        className={props.trigger ? undefined : "input-combo"}
        aria-label={props.label}
        aria-haspopup="listbox"
        title={value ? refLabel(value) : undefined}
        popoverTarget={id}
        onKeyDown={(event) => {
          if (event.key.length !== 1 || event.key === " " || event.ctrlKey || event.altKey || event.metaKey) return;
          event.preventDefault();
          // Chữ gõ để tìm không được chạy phím tắt P, G, W của show.
          event.stopPropagation();
          // Gõ nhanh thì phím thứ hai tới trước khi ô tìm nhận con trỏ, nên phải gom lại.
          const { key } = event;
          setFirst((typed) => typed + key);
          if (!popover.current!.matches(":popover-open")) event.currentTarget.click();
        }}
      >
        {props.trigger ?? (
          <>
            <span>{value ? numbered(value) : props.empty}</span>
            <MenuOpenIcon aria-hidden />
          </>
        )}
      </button>
      <div
        ref={popover}
        id={id}
        popover="auto"
        className="panel input-combo-list"
        onToggle={(event) => {
          // React đẩy sự kiện này lên bảng bên ngoài, làm bảng đó tưởng chính nó vừa đóng.
          event.stopPropagation();
          if (event.newState === "open") setOpen(true);
          else reset();
        }}
      >
        {open && (
          <Options
            {...props}
            first={first}
            onCancel={close}
            onPick={(ref) => {
              close();
              if (ref === null || !value || refId(ref) !== refId(value)) props.onChange(ref);
            }}
          />
        )}
      </div>
    </>
  );
}

const numbered = (ref: InputRef) => (ref.number > 0 ? `${ref.number}. ${refLabel(ref)}` : refLabel(ref));

function Options(props: Sources & { label: string; value: InputRef | null; empty?: string; first: string; onCancel: () => void; onPick: (ref: InputRef | null) => void }) {
  const { value, inputs, used, empty, onPick } = props;
  const id = useId();
  const search = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLUListElement>(null);
  const pictures = useAnyThumb();
  const [query, setQuery] = useState(props.first);
  const [moved, setMoved] = useState<number | null>(null);
  const options = useMemo(() => inputOptions(value, inputs, used), [value, inputs, used]);
  const searching = query.trim() !== "";
  const found: (InputRef | null)[] = [...(searching || empty === undefined ? [] : [null]), ...searchRefs(options, query)];
  // Gõ đúng số input thì chọn sẵn input đó, dù tên của input khác cũng có con số ấy.
  const start = found.findIndex((ref) => (searching ? String(ref?.number) === query.trim() : ref && value && refId(ref) === refId(value)));
  const at = Math.min(moved ?? Math.max(start, 0), found.length - 1);

  useLayoutEffect(() => {
    const input = search.current!;
    input.focus();
    input.setSelectionRange(input.value.length, input.value.length);
  }, []);
  // Chỉ cuộn trong danh sách, không kéo theo bảng bên ngoài.
  useLayoutEffect(() => {
    const box = list.current!;
    const row = box.children[at] as HTMLElement | undefined;
    if (!row) return;
    if (row.offsetTop < box.scrollTop) box.scrollTop = row.offsetTop - 4;
    else if (row.offsetTop + row.offsetHeight > box.scrollTop + box.clientHeight) box.scrollTop = row.offsetTop + row.offsetHeight - box.clientHeight + 4;
  }, [at]);

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.nativeEvent.isComposing) return;
    const step = { ArrowDown: 1, ArrowUp: -1 }[event.key];
    if (step) setMoved(Math.max(0, Math.min(at + step, found.length - 1)));
    else if (event.key === "Enter") {
      const ref = found[at];
      if (ref !== undefined) onPick(ref);
    } else if (event.key === "Escape") props.onCancel(); // Nếu không, ô tìm chỉ xóa chữ và vẫn mở.
    else return;
    event.preventDefault();
  };

  return (
    <>
      <input
        ref={search}
        type="search"
        role="combobox"
        aria-expanded
        aria-controls={id}
        aria-activedescendant={at < 0 ? undefined : `${id}-${at}`}
        aria-label={t("command-input-search")}
        placeholder={t("combo-search")}
        value={query}
        onChange={(event) => {
          setQuery(event.target.value);
          setMoved(null);
        }}
        onKeyDown={onKeyDown}
      />
      <ul ref={list} id={id} className="input-list" role="listbox" aria-label={props.label} data-pictures={pictures}>
        {found.map((ref, index) => {
          const Icon = GROUP_ICONS[(ref && inputs && findInput(inputs, ref))?.group ?? "other"];
          return (
            <li key={ref ? refId(ref) : ""} id={`${id}-${index}`} role="option" aria-selected={index === at} title={ref?.title} onClick={() => onPick(ref)}>
              {ref ? (
                <>
                  <span className="input-picture">
                    <Thumb inputKey={ref.key} fallback={<Icon aria-hidden />} />
                  </span>
                  <b>{ref.number}</b>
                  <span>{refLabel(ref)}</span>
                </>
              ) : (
                <span className="muted">{empty}</span>
              )}
            </li>
          );
        })}
      </ul>
      {found.length === 0 && <small className="muted">{t(options.length > 0 ? "command-input-no-match" : "command-input-none")}</small>}
    </>
  );
}
