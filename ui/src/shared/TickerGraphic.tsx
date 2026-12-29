import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { TickerMode } from "./bindings/TickerMode";

export interface TickerData {
  lines: string[];
  mode: TickerMode;
  speed: number;
  seconds: number;
  /** Giờ của app lúc gửi. */
  now: number;
}

/** Ticker trên khung 1920×1080, nền trong. Không có tin nào thì không hiện gì. */
export function TickerGraphic({ data }: { data: TickerData }) {
  if (data.lines.length === 0) return <div className="graphic" data-ticker="empty" />;
  return (
    <div className="graphic" data-ticker={data.mode}>
      <div className="g-ticker">{data.mode === "scroll" ? <Scroll lines={data.lines} speed={data.speed} /> : <Flip data={data} />}</div>
    </div>
  );
}

/** Chạy ngang liên tục. Đổi tin thì chạy tiếp từ chỗ đang chạy, không nhảy về đầu. */
function Scroll({ lines, speed }: { lines: string[]; speed: number }) {
  const track = useRef<HTMLDivElement>(null);
  const once = useRef<HTMLDivElement>(null);
  const offset = useRef(0);
  const [copies, setCopies] = useState(2);
  const text = lines.join("\n");
  useLayoutEffect(() => {
    // Ít tin thì lặp lại cho kín khung, để không có khoảng trống chạy qua.
    const width = once.current?.offsetWidth ?? 0;
    if (width > 0) setCopies(Math.min(40, Math.ceil(1920 / width) + 1));
  }, [text]);
  useEffect(() => {
    let frame = 0;
    let last = performance.now();
    const step = (now: number) => {
      const width = once.current?.offsetWidth ?? 0;
      // Trang vừa bị ẩn thì khung hình kế tới rất muộn, không cho nhảy một quãng dài.
      offset.current += (speed * Math.min(now - last, 100)) / 1000;
      last = now;
      if (width > 0) offset.current %= width;
      if (track.current) track.current.style.transform = `translate3d(${-offset.current}px,0,0)`;
      frame = requestAnimationFrame(step);
    };
    frame = requestAnimationFrame(step);
    return () => cancelAnimationFrame(frame);
  }, [speed]);
  return (
    <div ref={track} className="g-track">
      {Array.from({ length: copies }, (_, copy) => (
        <div key={copy} ref={copy === 0 ? once : undefined} aria-hidden={copy > 0}>
          {lines.map((line, index) => (
            <span key={index}>{line}</span>
          ))}
        </div>
      ))}
    </div>
  );
}

/** Lật từng tin theo giờ của app, nên mọi nơi lật cùng lúc với title. */
function Flip({ data }: { data: TickerData }) {
  const { lines, seconds, now } = data;
  const anchor = useRef({ now, at: performance.now() });
  if (anchor.current.now !== now) anchor.current = { now, at: performance.now() };
  const read = () => Math.floor((anchor.current.now + performance.now() - anchor.current.at) / (seconds * 1000)) % lines.length;
  const [at, setAt] = useState(read);
  useEffect(() => {
    const timer = setInterval(() => setAt(read()), 100);
    return () => clearInterval(timer);
  });
  const index = Math.min(at, lines.length - 1);
  return (
    <div key={index} className="g-flip">
      {lines[index]}
    </div>
  );
}
