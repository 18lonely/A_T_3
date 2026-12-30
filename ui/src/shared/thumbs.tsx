import { createContext, useContext, useEffect, useMemo, useSyncExternalStore, type ReactNode } from "react";
import type { ThumbBackend } from "./backend";
import type { CueItem } from "./bindings/CueItem";
import type { Input } from "./bindings/Input";
import type { ThumbSource } from "./bindings/ThumbSource";
import type { ThumbsView } from "./bindings/ThumbsView";

/**
 * Danh sách ảnh hiện có, đặt ngoài React. Mỗi ảnh chỉ theo dõi số bản của chính nó,
 * nên khi một ảnh đổi thì timeline 500 cue không phải vẽ lại.
 */
class ThumbStore {
  view: ThumbsView = { source: "off", count: 0, revisions: {} };
  /** Khóa ảnh của từng mục Video List, theo `khóa input#số mục`. */
  private items = new Map<string, string>();
  private listeners = new Set<() => void>();

  constructor(readonly backend: ThumbBackend) {}

  subscribe = (listener: () => void) => {
    if (this.listeners.size === 0) this.start();
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
      if (this.listeners.size === 0) this.stop();
    };
  };
  /** Danh sách mục chỉ đổi khi người dùng sửa Video List trong vMix. */
  setLists(inputs: Input[]) {
    const next = new Map(inputs.flatMap((i) => i.items.map((item, index) => [`${i.key}#${index + 1}`, item.key])));
    if (next.size === this.items.size && [...next].every(([id, key]) => this.items.get(id) === key)) return;
    this.items = next;
    for (const listener of this.listeners) listener();
  }

  /** Lệnh chọn mục thì lấy ảnh của mục đó, chưa có thì lấy ảnh của cả danh sách. */
  pictureOf(item: CueItem): string | null {
    if (item.type !== "vmix" || !item.input) return null;
    const chosen = item.function === "SelectIndex" ? this.items.get(`${item.input.key}#${item.params.Value}`) : undefined;
    return chosen && this.view.revisions[chosen] !== undefined ? chosen : item.input.key;
  }

  private stop = () => {};
  private start() {
    this.stop = this.backend.watchThumbs((view) => {
      this.view = view;
      for (const listener of this.listeners) listener();
    });
  }
}

const Context = createContext<ThumbStore | null>(null);

export function ThumbProvider({ backend, children }: { backend: ThumbBackend; children: ReactNode }) {
  const store = useMemo(() => new ThumbStore(backend), [backend]);
  return <Context value={store}>{children}</Context>;
}

function useThumbs<T extends string | number | boolean | undefined>(select: (view: ThumbsView) => T): T {
  const store = useContext(Context)!;
  return useSyncExternalStore(store.subscribe, () => select(store.view));
}

export const useThumbSource = (): ThumbSource => useThumbs((view) => view.source);
export const useThumbCount = () => useThumbs((view) => view.count);
/** Có ảnh nào không, kể cả ảnh nằm trong file kế hoạch. */
export const useAnyThumb = () => useThumbs((view) => Object.keys(view.revisions).length > 0);

/** Cập nhật danh sách mục mỗi khi trạng thái vMix đổi. */
export function useListPictures(inputs: Input[] | null) {
  const store = useContext(Context)!;
  useEffect(() => store.setLists(inputs ?? []), [inputs, store]);
}

/** Ảnh trên nút lệnh. */
export function CommandThumb({ item }: { item: CueItem }) {
  const store = useContext(Context)!;
  const key = useSyncExternalStore(store.subscribe, () => store.pictureOf(item));
  return key && <Thumb inputKey={key} />;
}

/** Ảnh thu nhỏ của input. Chưa có ảnh thì hiện `fallback`. */
export function Thumb({ inputKey, className = "thumb", fallback = null }: { inputKey: string; className?: string; fallback?: ReactNode }) {
  const { backend } = useContext(Context)!;
  const revision = useThumbs((view) => view.revisions[inputKey]);
  if (revision === undefined) return fallback;
  return <img className={className} alt="" loading="lazy" draggable={false} src={backend.thumbUrl(inputKey, revision)} />;
}
