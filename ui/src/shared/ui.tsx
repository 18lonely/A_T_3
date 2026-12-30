import { cloneElement, useCallback, useEffect, useId, useLayoutEffect, useRef, useState, useSyncExternalStore, type ButtonHTMLAttributes, type ReactElement, type ReactNode } from "react";
import { t } from "./i18n";
import { ClearIcon, DeleteIcon } from "./icons";

type ButtonProps = ButtonHTMLAttributes<HTMLButtonElement>;

export function IconButton({ label, children, className = "", ...rest }: ButtonProps & { label: string }) {
  return (
    <button type="button" className={`icon-button ${className}`} title={label} aria-label={label} {...rest}>
      {children}
    </button>
  );
}

/** Xóa cần bấm hai lần. Trạng thái chờ tự hết sau 3 giây (BR-08). */
export function useTwoStep(action: () => void) {
  const [armed, setArmed] = useState(false);
  useEffect(() => {
    if (!armed) return;
    const timer = setTimeout(() => setArmed(false), 3000);
    return () => clearTimeout(timer);
  }, [armed]);
  const press = () => {
    setArmed(!armed);
    if (armed) action();
  };
  return { armed, press };
}

export function RemoveButton({ label, onRemove }: { label: string; onRemove: () => void }) {
  const { armed, press } = useTwoStep(onRemove);
  return armed ? (
    <button type="button" className="armed" onClick={press}>
      {t("confirm-again")}
    </button>
  ) : (
    <IconButton label={label} onClick={press}>
      <DeleteIcon aria-hidden />
    </IconButton>
  );
}

/** Mũi tên lên xuống đi qua các mục của menu. */
export function moveInMenu(event: React.KeyboardEvent<HTMLElement>) {
  const step = { ArrowDown: 1, ArrowUp: -1 }[event.key];
  if (!step) return;
  event.preventDefault();
  event.stopPropagation();
  const items = [...event.currentTarget.querySelectorAll<HTMLElement>("button:not(:disabled)")];
  const at = items.indexOf(document.activeElement as HTMLElement);
  items.at((at + step) % items.length)?.focus();
}

/** Menu thả xuống. Nội dung chỉ dựng khi mở, vì mỗi cue có một menu. */
export function Menu(props: { label: string; trigger: ReactNode; className?: string; children: ReactNode }) {
  const id = useId();
  const [open, setOpen] = useState(false);
  const panel = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (open) panel.current?.querySelector<HTMLElement>("button:not(:disabled)")?.focus();
  }, [open]);

  return (
    <>
      <button type="button" className={props.className} title={props.label} aria-label={props.label} popoverTarget={id}>
        {props.trigger}
      </button>
      <div
        ref={panel}
        id={id}
        popover="auto"
        className="menu"
        onToggle={(event) => setOpen(event.newState === "open")}
        onKeyDown={moveInMenu}
        onDoubleClick={(event) => event.stopPropagation()}
        onClick={(event) => {
          event.stopPropagation();
          const button = (event.target as HTMLElement).closest("button");
          if (button && button.dataset.stay === undefined) panel.current?.hidePopover();
        }}
      >
        {open && props.children}
      </div>
    </>
  );
}

/** Menu mở bằng chuột phải tại điểm bấm. Mỗi lần mở cần một `key` mới. */
export function ContextMenu(props: { x: number; y: number; label: string; onClose: () => void; children: ReactNode }) {
  const { x, y } = props;
  const panel = useRef<HTMLDivElement>(null);
  const [place, setPlace] = useState({ left: x, top: y });
  useLayoutEffect(() => {
    const element = panel.current!;
    element.showPopover();
    // Không dùng getBoundingClientRect: lúc này menu còn đang lớn dần, đo sẽ ra nhỏ hơn thật.
    setPlace({
      left: Math.max(4, Math.min(x, window.innerWidth - element.offsetWidth - 4)),
      top: Math.max(4, Math.min(y, window.innerHeight - element.offsetHeight - 4)),
    });
    element.querySelector<HTMLElement>("button")?.focus();
  }, [x, y]);
  return (
    <div
      ref={panel}
      popover="auto"
      className="menu context-menu"
      role="group"
      aria-label={props.label}
      style={place}
      onToggle={(event) => event.newState === "closed" && props.onClose()}
      onKeyDown={moveInMenu}
      onContextMenu={(event) => event.preventDefault()}
      onClick={(event) => {
        const button = (event.target as HTMLElement).closest("button");
        if (button && button.dataset.stay === undefined) panel.current?.hidePopover();
      }}
    >
      {props.children}
    </div>
  );
}

/** Bảng nhỏ mở từ một nút. Bên trong có ô nhập, nên bấm vào không tự đóng như menu. */
export function Panel(props: {
  label: string;
  /** Thêm vào dòng gợi ý của nút. */
  hint: string;
  className: string;
  trigger: ReactNode;
  children: ReactNode;
}) {
  const id = useId();
  const [open, setOpen] = useState(false);
  return (
    <>
      <button
        type="button"
        title={`${props.label}. ${props.hint}`}
        popoverTarget={id}
      >
        {props.trigger}
      </button>
      <div
        id={id}
        popover="auto"
        role="dialog"
        aria-label={props.label}
        className={`panel ${props.className}`}
        onToggle={(event) => setOpen(event.newState === "open")}
      >
        {open && props.children}
      </div>
    </>
  );
}

export function MenuDelete({ label, onDelete }: { label: string; onDelete: () => void }) {
  const { armed, press } = useTwoStep(onDelete);
  return (
    <button type="button" className={armed ? "armed" : undefined} data-stay={armed ? undefined : ""} onClick={press}>
      <DeleteIcon aria-hidden />
      {armed ? t("confirm-again") : label}
    </button>
  );
}

/**
 * Hộp thoại. `onClose` được hỏi trước, nên người gọi có thể giữ hộp mở.
 * Ô hay nút nhận tiêu điểm lúc mở thì đánh dấu `data-focus`.
 */
export function Modal(props: {
  title: ReactNode;
  wide?: boolean;
  onClose: () => void;
  children: ReactNode;
  footer?: ReactNode;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const titleId = useId();
  useEffect(() => {
    const element = dialog.current!;
    element.showModal();
    // `autoFocus` của React chạy trước khi hộp hiện ra nên không có tác dụng, và nút Đóng sẽ nhận tiêu điểm.
    element.querySelector<HTMLElement>("[data-focus]")?.focus();
    return () => element.close();
  }, []);

  return (
    <dialog
      ref={dialog}
      className="modal"
      data-wide={props.wide}
      aria-labelledby={titleId}
      onCancel={(event) => {
        if (event.target !== dialog.current) return;
        event.preventDefault();
        props.onClose();
      }}
      // Chromium tự đóng khi bấm Esc hai lần liền. Mở lại để không mất phần đang sửa.
      onClose={(event) => {
        if (event.target === dialog.current && dialog.current.isConnected) dialog.current.showModal();
      }}
    >
      <header>
        <h2 id={titleId}>{props.title}</h2>
        <IconButton label={t("action-close")} onClick={props.onClose}>
          <ClearIcon aria-hidden />
        </IconButton>
      </header>
      <div className="modal-body">{props.children}</div>
      {props.footer && <footer>{props.footer}</footer>}
    </dialog>
  );
}

/** Nhãn nối với ô bằng `id`, để tên ô không lẫn dòng trợ giúp hay các lựa chọn bên trong. */
export function Field(props: {
  label: string;
  help?: ReactNode;
  className?: string;
  children: ReactElement<{ id?: string }>;
}) {
  const id = useId();
  return (
    <div className={`field ${props.className ?? ""}`}>
      <label htmlFor={id}>{props.label}</label>
      {cloneElement(props.children, { id })}
      {props.help && <small>{props.help}</small>}
    </div>
  );
}

export function Tabs<T extends string>(props: {
  value: T;
  options: { value: T; label: string }[];
  onChange: (value: T) => void;
}) {
  return (
    <div className="tabs" role="tablist">
      {props.options.map((option) => (
        <button
          key={option.value}
          type="button"
          role="tab"
          aria-selected={option.value === props.value}
          onClick={() => props.onChange(option.value)}
        >
          {option.label}
        </button>
      ))}
    </div>
  );
}

export interface Toast {
  id: number;
  tone: "info" | "error";
  title: string;
  body?: string;
  action?: { label: string; run: () => void };
}

export function Toasts({ list, onClose }: { list: Toast[]; onClose: (id: number) => void }) {
  return (
    <div className="toasts">
      {list.map((toast) => (
        <ToastCard key={toast.id} toast={toast} onClose={() => onClose(toast.id)} />
      ))}
    </div>
  );
}

function ToastCard({ toast, onClose }: { toast: Toast; onClose: () => void }) {
  const close = useRef(onClose);
  close.current = onClose;
  useEffect(() => {
    // Lỗi ở lại đến khi người dùng đóng.
    if (toast.tone === "error") return;
    const timer = setTimeout(() => close.current(), 8000);
    return () => clearTimeout(timer);
  }, [toast]);
  return (
    <div className="toast" data-tone={toast.tone} role={toast.tone === "error" ? "alert" : "status"}>
      <div>
        <strong>{toast.title}</strong>
        {toast.body && <p>{toast.body}</p>}
      </div>
      {toast.action && (
        <button
          type="button"
          onClick={() => {
            toast.action?.run();
            onClose();
          }}
        >
          {toast.action.label}
        </button>
      )}
      <IconButton label={t("action-close")} onClick={onClose}>
        <ClearIcon aria-hidden />
      </IconButton>
    </div>
  );
}

/**
 * Gửi lần lượt: lệnh sau chờ lệnh trước xong. Lõi nhận lệnh trên nhiều luồng, nên hai lệnh gửi liền nhau
 * có thể tới ngược thứ tự và lần bấm cuối không thắng. Đừng dùng cho nút quay và nút DỪNG của camera.
 */
export function useInOrder() {
  const last = useRef<Promise<unknown>>(Promise.resolve());
  return useCallback(<T,>(send: () => Promise<T>): Promise<T> => {
    const next = last.current.then(send);
    last.current = next.catch(() => {});
    return next;
  }, []);
}

/** Giữ lựa chọn xem trên máy này. Mọi nơi dùng cùng `key` đổi theo ngay. */
export function useStored<T extends string>(key: string, initial: T): [T, (value: T) => void] {
  const value = useSyncExternalStore(watchStored, () => localStorage.getItem(key) as T | null) ?? initial;
  return [
    value,
    (next) => {
      localStorage.setItem(key, next);
      for (const listener of storedListeners) listener();
    },
  ];
}
const storedListeners = new Set<() => void>();
function watchStored(listener: () => void) {
  storedListeners.add(listener);
  return () => void storedListeners.delete(listener);
}

/** Một nhóm nút, chọn đúng một. */
export function Segmented<T extends string>(props: {
  label: string;
  value: T;
  options: { value: T; label: string }[];
  onChange: (value: T) => void;
}) {
  return (
    <div className="segmented" role="group" aria-label={props.label}>
      {props.options.map(({ value, label }) => (
        <button key={value} type="button" aria-pressed={value === props.value} onClick={() => props.onChange(value)}>
          {label}
        </button>
      ))}
    </div>
  );
}

/** Ô nhập có định dạng riêng. Gõ sai thì báo viền, rời ô thì trở về giá trị đúng gần nhất. */
export function ParsedInput<T>(props: {
  id?: string;
  value: T;
  format: (value: T) => string;
  parse: (text: string) => T | null;
  placeholder: string;
  onChange: (value: T) => void;
}) {
  const [text, setText] = useState<string | null>(null);
  return (
    <input
      id={props.id}
      placeholder={props.placeholder}
      value={text ?? props.format(props.value)}
      aria-invalid={text !== null && props.parse(text) === null}
      onChange={(event) => {
        setText(event.target.value);
        const value = props.parse(event.target.value);
        if (value !== null) props.onChange(value);
      }}
      onBlur={() => setText(null)}
    />
  );
}
