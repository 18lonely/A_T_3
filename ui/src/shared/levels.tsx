import { createContext, useContext, useEffect, useRef } from "react";
import type { Levels } from "./bindings/Levels";

/** Đỉnh đứng lại chừng này rồi mới rơi. */
const HOLD = 1500;
const SILENT = [0, 0] as const;

/**
 * Đồng hồ mức, đặt ngoài React: mười lần mỗi giây cho cả trăm dải thì không thể vẽ lại cả bảng.
 * Mỗi đồng hồ tự nghe dải của nó và chỉ đổi `transform`.
 */
export class LevelStore {
  private levels: Levels = { buses: {}, inputs: {}, timeA: "", timeB: "" };
  private listeners = new Set<() => void>();

  update(levels: Levels) {
    this.levels = levels;
    for (const listener of this.listeners) listener();
  }

  /** `ids` là mã dải, `bus:A` hoặc `input:<khóa>`. Nhiều dải thì lấy mức to nhất. */
  read(ids: readonly string[]): readonly [number, number] {
    let [left, right] = SILENT as readonly [number, number];
    for (const id of ids) {
      const [kind, key] = [id.slice(0, id.indexOf(":")), id.slice(id.indexOf(":") + 1)];
      const own = (kind === "bus" ? this.levels.buses : this.levels.inputs)[key];
      if (own) [left, right] = [Math.max(left, own[0]), Math.max(right, own[1])];
    }
    return [left, right];
  }

  times = () => [this.levels.timeA, this.levels.timeB] as const;

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => void this.listeners.delete(listener);
  };
}

/**
 * Báo khi một dải vào hoặc ra khỏi màn hình. Show 200 input có 800 thanh đồng hồ: cho chạy hết thì cuộn
 * timeline bị giật, dù chỉ thấy được khoảng mười dải.
 */
const shown = new WeakMap<Element, (visible: boolean) => void>();
let observer: IntersectionObserver | null = null;
function watchVisible(element: Element, onChange: (visible: boolean) => void): () => void {
  observer ??= new IntersectionObserver((entries) => {
    for (const entry of entries) shown.get(entry.target)?.(entry.isIntersecting);
  });
  shown.set(element, onChange);
  observer.observe(element);
  return () => {
    observer!.unobserve(element);
    shown.delete(element);
  };
}

export const LevelContext = createContext<LevelStore | null>(null);

/** Đồng hồ mức hai kênh có vạch giữ đỉnh. Chỉ để nhìn, nên ẩn với trình đọc màn hình. */
export function Meter({ ids }: { ids: readonly string[] }) {
  const store = useContext(LevelContext)!;
  const box = useRef<HTMLDivElement>(null);
  const key = ids.join(" ");
  useEffect(() => {
    const list = key ? key.split(" ") : [];
    const channels = [...box.current!.children].map((channel) => ({
      cover: channel.children[0] as HTMLElement,
      peak: channel.children[1] as HTMLElement,
      shown: -1,
      top: -1,
      at: 0,
    }));
    let timer: ReturnType<typeof setTimeout> | undefined;
    const draw = () => {
      const now = performance.now();
      const levels = store.read(list);
      let falling = false;
      channels.forEach((channel, index) => {
        const level = levels[index]!;
        if (level >= channel.top || now - channel.at >= HOLD) {
          if (level !== channel.top) channel.peak.style.transform = `translateY(${-level / 10}%)`;
          channel.top = level;
          channel.at = now;
        } else falling = true;
        if (level !== channel.shown) channel.cover.style.transform = `scaleY(${1 - level / 1000})`;
        channel.shown = level;
      });
      clearTimeout(timer);
      // Tiếng tắt hẳn thì lõi không gửi gì thêm, nên phải tự hẹn lúc cho đỉnh rơi.
      if (falling) timer = setTimeout(draw, HOLD);
    };
    draw();
    let stop = () => {};
    // Dải ngoài màn hình thì không dựng (`content-visibility`), nên theo dõi khung của cả dải.
    const unwatch = watchVisible(box.current!.closest(".strip") ?? box.current!, (visible) => {
      stop();
      clearTimeout(timer);
      stop = visible ? store.subscribe(draw) : () => {};
      if (visible) draw();
    });
    return () => {
      unwatch();
      clearTimeout(timer);
      stop();
    };
  }, [store, key]);
  return (
    <div ref={box} className="meter" aria-hidden>
      {[0, 1].map((channel) => (
        <span key={channel}>
          <i className="meter-cover" />
          <i className="meter-peak" />
        </span>
      ))}
    </div>
  );
}
