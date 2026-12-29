import { createContext, useCallback, useContext, useSyncExternalStore } from "react";
import type { ConnectionView } from "./bindings/ConnectionView";
import type { InputRef } from "./bindings/InputRef";
import type { Tally as TallyState } from "./bindings/Tally";
import { t } from "./i18n";
import { refId } from "./overlays";

type OnAir = Exclude<TallyState, "off">;

/**
 * Tally theo từng input, đặt ngoài React. Kế hoạch lớn có hàng nghìn nút lệnh, nên khi tally
 * đổi chỉ các nút của đúng input đó được báo, timeline không vẽ lại.
 */
export class TallyStore {
  private tallies = new Map<string, OnAir>();
  private listeners = new Map<string, Set<() => void>>();

  /** Mất kết nối thì không còn biết gì đang lên sóng, nên bỏ hết khung. */
  update({ phase, vmix }: ConnectionView) {
    const old = this.tallies;
    this.tallies = new Map();
    for (const { key, number, tally } of (phase === "connected" && vmix?.inputs) || []) {
      if (tally === "off") continue;
      this.tallies.set(key, tally);
      // Lệnh từ file cũ có thể chỉ có số.
      this.tallies.set(`#${number}`, tally);
    }
    for (const id of new Set([...old.keys(), ...this.tallies.keys()])) {
      if (old.get(id) !== this.tallies.get(id)) this.listeners.get(id)?.forEach((listener) => listener());
    }
  }

  get = (id: string) => this.tallies.get(id);

  subscribe(id: string, listener: () => void) {
    const list = this.listeners.get(id) ?? new Set();
    this.listeners.set(id, list.add(listener));
    return () => {
      list.delete(listener);
    };
  }
}

export const TallyContext = createContext<TallyStore | null>(null);

/** Khung quanh nút lệnh có input đang lên sóng hoặc đang ở Preview (FR-24). Không đổi cỡ nút. */
export function Tally({ input }: { input: InputRef }) {
  const store = useContext(TallyContext)!;
  const id = refId(input);
  const subscribe = useCallback((listener: () => void) => store.subscribe(id, listener), [store, id]);
  const tally = useSyncExternalStore(subscribe, () => store.get(id));
  if (!tally) return null;
  return <i className="item-tally" data-tally={tally} role="img" aria-label={t(`input-on-${tally}`)} />;
}
