import type { CameraView } from "./bindings/CameraView";
import type { PtzCamera } from "./bindings/PtzCamera";
import type { PtzMove } from "./bindings/PtzMove";

/** Pan, tilt, zoom, focus. Phải, lên, zoom vào, nét xa là số dương, từ −1 đến 1. */
export type Way = readonly [pan: number, tilt: number, zoom: number, focus: number];
export const STILL: Way = [0, 0, 0, 0];

/** Còn giữ thì nhắc lại. Lõi coi im lặng quá 400 ms là đã mất nguồn điều khiển (BR-36). */
const KEEP = 120;
/** Cần ảo gửi cả trăm lần mỗi giây khi kéo nhanh, nên giãn ra. */
const EVERY = 40;

const isStill = (way: Way) => way.every((value) => value === 0);
const clamp = (value: number) => Math.min(1, Math.max(-1, value));

/**
 * Tay đang giữ những gì trên một camera, đặt ngoài React: lúc máy bận, nhiều lần di tay tới trước
 * khi giao diện vẽ lại, nên giá trị mới nhất phải nằm ở đây chứ không nằm trong state.
 *
 * Mỗi tin là toàn bộ những gì đang giữ, có số thứ tự. Tin dừng đi ngay, không xếp sau nhịp nào.
 */
export class Hold {
  private held = new Map<string, Way>();
  private sent: Way = STILL;
  private at = 0;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private seq = 0;
  /** Mỗi lần mở trang là một nơi điều khiển mới, vì số thứ tự đếm lại từ đầu. */
  private readonly holder = `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`;

  constructor(private readonly send: (order: PtzMove) => void) {}

  /** `id` là nút hoặc cần đang được giữ. Giữ nhiều thứ cùng lúc thì cộng lại. */
  set(id: string, way: Way) {
    if (isStill(way)) this.held.delete(id);
    else this.held.set(id, way);
    const now = this.total();
    // Bắt đầu và dừng thì gửi ngay. Đổi tốc độ giữa chừng thì chờ tới nhịp.
    if (isStill(now) !== isStill(this.sent)) this.flush();
    else if (!isStill(now)) this.plan(Math.max(0, this.at + EVERY - Date.now()));
  }

  drop = (id: string) => {
    if (this.held.has(id)) this.set(id, STILL);
  };

  /** Mất focus, đóng bảng, rời trang. */
  dropAll = () => {
    this.held.clear();
    if (!isStill(this.sent)) this.flush();
  };

  get active() {
    return this.held.size > 0;
  }

  private total(): Way {
    const sum = [0, 0, 0, 0];
    for (const way of this.held.values()) way.forEach((value, axis) => (sum[axis]! += value));
    return sum.map(clamp) as unknown as Way;
  }

  private plan(wait: number) {
    clearTimeout(this.timer);
    this.timer = setTimeout(() => this.flush(), wait);
  }

  private flush() {
    clearTimeout(this.timer);
    const [pan, tilt, zoom, focus] = (this.sent = this.total());
    this.at = Date.now();
    this.seq += 1;
    if (!isStill(this.sent)) this.plan(KEEP);
    this.send({ holder: this.holder, seq: this.seq, pan, tilt, zoom, focus });
  }
}

/** Tám hướng, theo hàng của bảng nút. Ô giữa là HOME. */
export const ARROWS = [
  { id: "upleft", way: [-1, 1, 0, 0] },
  { id: "up", way: [0, 1, 0, 0] },
  { id: "upright", way: [1, 1, 0, 0] },
  { id: "left", way: [-1, 0, 0, 0] },
  null,
  { id: "right", way: [1, 0, 0, 0] },
  { id: "downleft", way: [-1, -1, 0, 0] },
  { id: "down", way: [0, -1, 0, 0] },
  { id: "downright", way: [1, -1, 0, 0] },
] as const satisfies readonly ({ id: string; way: Way } | null)[];

/** Trạng thái mà bấm vào chắc chắn không có tác dụng. Mất trả lời thì vẫn cho bấm. */
export const cameraBlocked = ({ state }: CameraView) =>
  ["incomplete", "missingInput", "badAddress", "locked", "mock"].includes(state);

/** Hai camera đang hiện. Lựa chọn cũ có thể đã bị xóa, và hai chỗ không hiện cùng một camera. */
export function shownPair(cameras: CameraView[], first: string, second: string): CameraView[] {
  const a = cameras.find((camera) => camera.id === first) ?? cameras.find((camera) => camera.id !== second) ?? cameras[0];
  const b = cameras.find((camera) => camera.id === second && camera !== a) ?? cameras.find((camera) => camera !== a);
  return [a, b].filter((camera) => camera !== undefined);
}

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

/** Lấy từng mục người dùng đã sửa trong form, mục nào không đụng tới thì giữ giá trị mới nhất. */
function keepEdits<T extends object>(latest: T, before: T, after: T): T {
  const edits = Object.entries(after).filter(([key, value]) => !same(value, before[key as keyof T]));
  return { ...latest, ...Object.fromEntries(edits) };
}

/**
 * Lưu form khai báo camera. Trong lúc form đang mở, tốc độ, đèn, tự bám hay input ảo của preset có thể
 * vừa đổi ở bảng PTZ hoặc trên máy tính bảng, nên không được ghi đè chúng bằng giá trị cũ của form.
 */
export function mergeCamera(latest: PtzCamera, before: PtzCamera, after: PtzCamera): PtzCamera {
  const numbers = [...new Set([...latest.presets, ...after.presets].map((preset) => preset.number))].sort((a, b) => a - b);
  // Đổi đường điều khiển thì các input ảo cũ không còn nghĩa, nên lấy nguyên của form.
  const moved = after.link.type !== before.link.type;
  const empty = (number: number) => ({ number, name: "", input: null });
  const find = (camera: PtzCamera, number: number) => camera.presets.find((preset) => preset.number === number) ?? empty(number);
  return {
    ...keepEdits(latest, before, after),
    track: keepEdits(latest.track, before.track, after.track),
    presets: moved ? after.presets : numbers.map((n) => keepEdits(find(latest, n), find(before, n), find(after, n))),
  };
}
