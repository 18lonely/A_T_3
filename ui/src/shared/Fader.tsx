import { useEffect, useRef, useState } from "react";
import { t } from "./i18n";

/** Lõi gửi nhiều nhất một lệnh mỗi 80 ms. Ở đây chỉ cần đừng gọi lõi dày hơn mức đó. */
const EVERY = 80;
/** Thả tay ra thì vMix cần một lúc mới báo lại đúng mức vừa đặt. */
const SETTLE = 1200;

/** dB của một vị trí fader. vMix: biên độ = (vị trí / 100)^4. */
export function decibels(level: number): string {
  if (level <= 0) return "−∞";
  const db = 80 * Math.log10(level / 100);
  return db > -0.05 ? "0" : `−${Math.abs(db).toFixed(db > -10 ? 1 : 0).replace(".", ",")}`;
}

/** Gọi `send` nhiều nhất một lần mỗi `EVERY`, và luôn gọi với giá trị cuối. */
export function useLatest(send: (value: number) => void) {
  const state = useRef({ send, next: null as number | null, busy: false });
  state.current.send = send;
  const [push] = useState(() => (value: number) => {
    const s = state.current;
    s.next = value;
    if (s.busy) return;
    const tick = () => {
      if (s.next === null) {
        s.busy = false;
        return;
      }
      const latest = s.next;
      s.next = null;
      s.busy = true;
      s.send(latest);
      setTimeout(tick, EVERY);
    };
    tick();
  });
  return push;
}

/** Vạch chia, theo dB. */
const MARKS = [0, -6, -12, -20, -30, -50].map((db) => 100 * 10 ** (db / 80));

/**
 * Fader dọc 0–100. Kéo theo quãng tay di chuyển chứ không nhảy tới chỗ vừa chạm, để lỡ chạm
 * vào giữa thanh cũng không làm tiếng nhảy mức.
 */
export function Fader(props: {
  label: string;
  level: number;
  disabled: boolean;
  onChange: (level: number) => void;
}) {
  const { level, disabled } = props;
  const [draft, setDraft] = useState<number | null>(null);
  const drag = useRef<{ y: number; from: number; height: number } | null>(null);
  const send = useLatest(props.onChange);
  const [released, setReleased] = useState(0);
  /**
   * Mức vừa đặt. Lúc máy bận, nhiều lần di tay tới trước khi React vẽ lại, nên không so với
   * mức đang vẽ được: kéo đi rồi về chỗ cũ sẽ bị coi là không đổi.
   */
  const latest = useRef<number | null>(null);

  useEffect(() => {
    if (draft === null || drag.current) return;
    // Đã khớp với vMix, hoặc chờ đủ lâu mà vMix nói khác.
    const settle = () => {
      latest.current = null;
      setDraft(null);
    };
    if (draft === level) return settle();
    const timer = setTimeout(settle, SETTLE);
    return () => clearTimeout(timer);
  }, [draft, level, released]);

  const shown = Math.round(draft ?? level);
  const change = (value: number) => {
    const next = Math.min(100, Math.max(0, value));
    const before = Math.round(latest.current ?? level);
    latest.current = next;
    setDraft(next);
    if (Math.round(next) !== before) send(Math.round(next));
  };
  const drop = () => {
    if (!drag.current) return;
    drag.current = null;
    // React vẽ việc thả tay trước các lần di tay còn chờ, nên đặt lại mức cuối ở đây.
    setDraft(latest.current);
    setReleased((n) => n + 1);
  };
  return (
    <div
      className="fader"
      role="slider"
      tabIndex={disabled ? -1 : 0}
      aria-label={props.label}
      aria-orientation="vertical"
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={shown}
      aria-valuetext={t("mixer-level", { level: shown, db: decibels(shown) })}
      aria-disabled={disabled}
      onPointerDown={(event) => {
        if (disabled || event.button !== 0) return;
        event.currentTarget.setPointerCapture(event.pointerId);
        const height = event.currentTarget.querySelector(".fader-track")!.getBoundingClientRect().height;
        drag.current = { y: event.clientY, from: latest.current ?? level, height };
      }}
      onPointerMove={(event) => {
        const start = drag.current;
        if (start) change(start.from + ((start.y - event.clientY) / start.height) * 100);
      }}
      onPointerUp={drop}
      onPointerCancel={drop}
      onLostPointerCapture={drop}
      onKeyDown={(event) => {
        const step = { ArrowUp: 1, ArrowRight: 1, ArrowDown: -1, ArrowLeft: -1, PageUp: 10, PageDown: -10 }[event.key];
        if (!step || disabled) return;
        event.preventDefault();
        change(Math.round(latest.current ?? level) + step);
      }}
    >
      <span className="fader-track">
        {MARKS.map((mark) => (
          <i key={mark} className="fader-mark" style={{ bottom: `${mark}%` }} />
        ))}
        <i className="fader-thumb" style={{ bottom: `${shown}%` }} />
      </span>
    </div>
  );
}
