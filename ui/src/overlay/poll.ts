import { useEffect, useState } from "react";

/** Hỏi app bốn lần mỗi giây. Mất kết nối thì giữ nguyên hình cuối, vì đồ họa đang ở trên sóng. */
const EVERY = 250;

export function usePolled<T>(url: string): T | null {
  const [value, setValue] = useState<T | null>(null);
  useEffect(() => {
    let active = true;
    let last = "";
    let timer: ReturnType<typeof setTimeout>;
    const ask = async () => {
      try {
        const answer = await fetch(url, { cache: "no-store", signal: AbortSignal.timeout(3000) });
        const text = await answer.text();
        if (active && answer.ok && text !== last) {
          last = text;
          setValue(JSON.parse(text) as T);
        }
      } catch {
        // Lần sau hỏi lại.
      }
      if (active) timer = setTimeout(ask, EVERY);
    };
    void ask();
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [url]);
  return value;
}
