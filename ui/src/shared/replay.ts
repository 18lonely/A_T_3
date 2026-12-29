import type { ReplayCommand } from "./bindings/ReplayCommand";
import type { ReplaySetup } from "./bindings/ReplaySetup";
import type { ReplayState } from "./bindings/ReplayState";
import type { ReplayTimes } from "./bindings/ReplayTimes";
import type { VmixState } from "./bindings/VmixState";
import { t } from "./i18n";

export const REPLAY_TIMES: Record<ReplayTimes, readonly [number, number, number]> = {
  standard: [5, 10, 20],
  long: [10, 20, 30],
  quick: [3, 5, 10],
};
export const TIME_SETS = Object.keys(REPLAY_TIMES) as ReplayTimes[];
export const MAX_CAMERAS = 16;
export const NO_REPLAY_SETUP: ReplaySetup = { cameras: 4, names: {}, times: "standard" };

/** Ba phím `,` `.` `/` ứng với ba mốc thời gian, theo phím vật lý. */
export const REPLAY_KEYS = ["Comma", "Period", "Slash"] as const;

export const cameraNumbers = (setup: ReplaySetup) => Array.from({ length: setup.cameras }, (_, index) => index + 1);
export const cameraName = (setup: ReplaySetup, camera: number) =>
  setup.names[String(camera)] || t("replay-camera", { number: camera });

/** Bàn replay đầy đủ cần vMix 30. */
export const hasDesk = (vmix: VmixState) => Number(vmix.version.split(".")[0]) >= 30;

/** Góc và tốc độ của kênh đang điều khiển. Chọn cả hai kênh thì lấy theo kênh A. */
export const current = (replay: ReplayState) =>
  replay.channel === "B"
    ? { camera: replay.cameraB, speed: replay.speedB }
    : { camera: replay.cameraA, speed: replay.speedA };

export type SendReplay = (command: ReplayCommand) => void;

/** `2026-12-28T19:30:05.120` thành `19:30:05.12`. */
export const timecode = (text: string) => /T(\d\d:\d\d:\d\d\.\d\d)/.exec(text)?.[1] ?? "--:--:--.--";
