import { useEffect, useState } from "react";
import type { AfterCue } from "./bindings/AfterCue";
import type { PlaybackView } from "./bindings/PlaybackView";

export const isPlaying = (view: PlaybackView) => view.state !== "idle";
/** Đang giữ hoặc đang lặp, tức là GO sẽ sang cue kế. */
export const waitsForGo = (view: PlaybackView) => view.state === "holding" || view.state === "looping";
/** Cue Chờ GO còn đang chạy: GO bỏ phần còn lại và sang cue kế ngay. */
export const goesEarly = (view: PlaybackView, after: AfterCue | undefined) =>
  view.state === "running" && after === "waitGo";

/** Đếm tiếp từ con số lõi vừa gửi. Dùng đồng hồ đơn điệu, nên chỉnh giờ Windows không làm sai. */
export function useCountdown(ms: number | null, running: boolean, view: unknown): number | null {
  const [anchor, setAnchor] = useState({ ms, at: performance.now() });
  const [now, setNow] = useState(anchor.at);
  useEffect(() => {
    const at = performance.now();
    setAnchor({ ms, at });
    setNow(at);
    if (!running || ms === null) return;
    const timer = setInterval(() => setNow(performance.now()), 100);
    return () => clearInterval(timer);
  }, [ms, running, view]);
  if (anchor.ms === null) return null;
  // Làm tròn lên: còn 0,4 giây vẫn hiện 00:01, hiện 00:00 đúng lúc hết.
  return Math.ceil(Math.max(0, anchor.ms - (running ? now - anchor.at : 0)) / 1000);
}
