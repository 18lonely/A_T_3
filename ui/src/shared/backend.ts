import type { RealVmix } from "./bindings/RealVmix";
import type { AirRow } from "./bindings/AirRow";
import type { ScoreBackend } from "./score";
import type { DeckOptions } from "./bindings/DeckOptions";
import type { DeckPreview } from "./bindings/DeckPreview";
import type { ScoreView } from "./bindings/ScoreView";
import type { TickerView } from "./bindings/TickerView";
import type { TitlesView } from "./bindings/TitlesView";
import type { ActionSpec } from "./bindings/ActionSpec";
import type { BackgroundView } from "./bindings/BackgroundView";
import type { ConnectionView } from "./bindings/ConnectionView";
import type { ControlSetup } from "./bindings/ControlSetup";
import type { ControlView } from "./bindings/ControlView";
import type { CueItem } from "./bindings/CueItem";
import type { CsvOptions } from "./bindings/CsvOptions";
import type { Found } from "./bindings/Found";
import type { FunctionSpec } from "./bindings/FunctionSpec";
import type { ImportReport } from "./bindings/ImportReport";
import type { InputRef } from "./bindings/InputRef";
import type { Levels } from "./bindings/Levels";
import type { LogPage } from "./bindings/LogPage";
import type { MixerView } from "./bindings/MixerView";
import type { ModuleView } from "./bindings/ModuleView";
import type { OutputId } from "./bindings/OutputId";
import type { OutputSource } from "./bindings/OutputSource";
import type { PlanDefaults } from "./bindings/PlanDefaults";
import type { PlaybackView } from "./bindings/PlaybackView";
import type { PlanEdit } from "./bindings/PlanEdit";
import type { PlanView } from "./bindings/PlanView";
import type { PtzCommand } from "./bindings/PtzCommand";
import type { PtzMove } from "./bindings/PtzMove";
import type { PtzSetup } from "./bindings/PtzSetup";
import type { PtzView } from "./bindings/PtzView";
import type { Recovery } from "./bindings/Recovery";
import type { ReplayCommand } from "./bindings/ReplayCommand";
import type { ScanResult } from "./bindings/ScanResult";
import type { Schedule } from "./bindings/Schedule";
import type { Settings } from "./bindings/Settings";
import type { Signal } from "./bindings/Signal";
import type { Strip } from "./bindings/Strip";
import type { Switch } from "./bindings/Switch";
import type { TallySetup } from "./bindings/TallySetup";
import type { TallyView } from "./bindings/TallyView";
import type { Theme } from "./bindings/Theme";
import type { ThumbSettings } from "./bindings/ThumbSettings";
import type { ThumbsView } from "./bindings/ThumbsView";
import type { WebSettings } from "./bindings/WebSettings";
import type { WebView } from "./bindings/WebView";

/** Đường nói chuyện với lõi Rust. Máy tính dùng Tauri, máy tính bảng sau này dùng HTTP. */
export interface Backend {
  settings(): Promise<Settings>;
  setTheme(theme: Theme): Promise<void>;
  /** Gọi ngay với trạng thái hiện tại, rồi gọi lại mỗi khi có thay đổi. */
  watchConnection(onView: (view: ConnectionView) => void): () => void;
  /** Ném `VmixError` nếu địa chỉ sai. Lỗi mạng báo qua `watchConnection`. */
  connect(host: string, port: number): Promise<void>;
  disconnect(): Promise<void>;
  /** Cho phép gửi lệnh tới vMix thật đang nối. Lỗi là `AllowError`. */
  allowVmix(vmix: RealVmix): Promise<void>;
  lockVmix(): Promise<void>;
  retry(): Promise<void>;

  watchThumbs(onView: (view: ThumbsView) => void): () => void;
  thumbUrl(key: string, revision: number): string;
  /** Đọc lại một ảnh, hoặc mọi ảnh nếu `key` là `null`. */
  refreshThumbs(key: string | null): Promise<void>;

  watchPlayback(onView: (view: PlaybackView) => void): () => void;
  /** Phát tiếp, nhảy tới cue `from`, hoặc bắt đầu, tùy trạng thái. Ném `PlayError`. */
  play(from: string | null): Promise<void>;
  pause(): Promise<void>;
  stop(): Promise<void>;
  /** `held` là cue đang giữ mà người bấm nhìn thấy, `from` là nơi bắt đầu khi đang nghỉ. Ném `PlayError`. */
  go(held: string | null, from: string | null): Promise<void>;
  setRepeat(on: boolean): Promise<void>;
  /** `null` là hủy hẹn giờ. */
  setSchedule(schedule: Schedule | null): Promise<void>;
  /** Chạy ngay một lệnh, không đụng tới cue đang chạy. Ném `Problem`. */
  runCommand(item: CueItem): Promise<void>;
  /** Đặt mọi video trong vMix về đầu. Trả về số video. Ném `Problem`. */
  rewindVideos(): Promise<number>;
  /** Quét thời lượng các mục `from` đến `to` của một Video List. Ném `ScanError`. */
  scanList(key: string, from: number, to: number): Promise<ScanResult>;
  stopScan(): Promise<void>;
  /** Bật tắt ngay một kênh overlay trong vMix. Ném `Problem`. */
  toggleOverlay(channel: number): Promise<void>;
  /** Bật đúng input này ở một kênh, `null` là tắt kênh. Ném `Problem`. */
  showOverlay(channel: number, input: InputRef | null): Promise<void>;
  /** Chuyển tab danh mục trong vMix. Ném `Problem`. */
  selectCategory(name: string): Promise<void>;

  watchMixer(onView: (view: MixerView) => void): () => void;
  /** Kéo fader. Gọi dồn dập được, lõi tự giãn ra và luôn gửi giá trị cuối. Ném `Problem`. */
  setLevel(strip: Strip, level: number): Promise<void>;
  /** Đưa mức về 0 hoặc trả lại mức cũ, khác mute của vMix (FR-42). Ném `Problem`. */
  setAudible(strip: Strip, on: boolean): Promise<void>;
  /** Bật hoặc tắt một đầu ra. Đã đúng như ý thì không gửi gì. Ném `Problem`. */
  setSwitch(to: Switch, on: boolean): Promise<void>;
  setOutput(output: OutputId, source: OutputSource): Promise<void>;
  /** Ném `Problem`. */
  replay(command: ReplayCommand): Promise<void>;
  /** Đồng hồ mức, mười lần mỗi giây. Chỉ đăng ký khi đang hiện trên màn hình. */
  watchLevels(onLevels: (levels: Levels) => void): () => void;

  watchPtz(onView: (view: PtzView) => void): () => void;
  /** Toàn bộ những gì tay đang giữ. Phải gửi lại đều khi còn giữ, xem `Hold`. Ném `Problem`. */
  ptzHold(camera: string, order: PtzMove): Promise<void>;
  /** Lệnh bấm một lần. Ném `Problem`. */
  ptzCommand(camera: string, command: PtzCommand): Promise<void>;
}

/** Phần điều khiển mà bảng Mixer, Đầu ra và Replay cần. Máy tính bảng có đủ phần này. */
export type ConsoleBackend = Pick<Backend, "setLevel" | "setAudible" | "setSwitch" | "setOutput" | "replay">;
export type PtzBackend = Pick<Backend, "ptzHold" | "ptzCommand">;
export type ThumbBackend = Pick<Backend, "watchThumbs" | "thumbUrl">;

/** Phần soạn kế hoạch, chỉ có trên máy tính. Các hàm về file ném `FileError`. */
export interface PlanBackend extends Backend, ScoreBackend {
  watchScore(onView: (view: ScoreView) => void): () => void;
  watchTitles(onView: (view: TitlesView) => void): () => void;
  watchTicker(onView: (view: TickerView) => void): () => void;
  /** Một trang của cấu hình sẽ xuất, `null` khi chưa mở kế hoạch. */
  companionPreview(options: DeckOptions, page: number): Promise<DeckPreview | null>;
  /** Ném `FileError`, `"badPin"` hoặc `"noPlan"`. `pin` là `null` thì file không có PIN. */
  exportCompanion(path: string, options: DeckOptions, base: string, pin: string | null): Promise<void>;
  catalog(): Promise<FunctionSpec[]>;
  watchPlan(onView: (view: PlanView) => void): () => void;
  /** Người dùng muốn thoát khi còn việc phải hỏi. */
  onCloseRequested(ask: () => void): () => void;
  quit(): Promise<void>;
  /** Trạng thái cho ô nhỏ hiện khi cửa sổ chính đang đóng. */
  watchBackground(onView: (view: BackgroundView) => void): () => void;
  openMain(): Promise<void>;
  /** Đang giữ máy không ngủ. */
  awake(): Promise<boolean>;
  /** Trả về trạng thái sau khi đổi, vẫn là `false` nếu Windows từ chối. */
  setAwake(on: boolean): Promise<boolean>;
  /** Phím tắt điều khiển vMix (FR-57). */
  setVmixKeys(on: boolean): Promise<void>;
  version(): Promise<string>;
  setThumbs(thumbs: ThumbSettings): Promise<void>;
  /** Cách phát ghi sẵn vào kế hoạch tạo mới. */
  setPlanDefaults(defaults: PlanDefaults): Promise<void>;
  /** Đọc thử một địa chỉ, chưa đổi máy đang nối. `null` khi đang ở Mock Mode. Ném `VmixError`. */
  checkVmix(host: string, port: number): Promise<Found | null>;
  watchWeb(onView: (view: WebView) => void): () => void;
  /** Có hiệu lực ngay, máy chủ mở lại nếu cần. Kết quả báo qua `watchWeb`. */
  setWeb(settings: WebSettings): Promise<void>;
  /** Trả `false` nếu không đặt được. Mọi máy đang nối phải nhập PIN mới. */
  setWebPin(pin: string): Promise<boolean>;

  /** Khai báo camera, có cả địa chỉ mạng nên chỉ dùng trên máy tính. */
  ptzSetup(): Promise<PtzSetup>;
  setPtzSetup(setup: PtzSetup): Promise<void>;
  watchTally(onView: (view: TallyView) => void): () => void;
  setTally(setup: TallySetup): Promise<void>;
  /** Gửi trạng thái sáng hoặc tắt của một quy tắc. Ném `Problem`. */
  testTally(id: string, on: boolean): Promise<void>;
  watchControls(onView: (view: ControlView) => void): () => void;
  /** Mọi hành động gán được cho MIDI và joystick. */
  actions(): Promise<ActionSpec[]>;
  setControls(setup: ControlSetup): Promise<void>;
  /** Chờ người dùng chạm vào thiết bị, hoặc thôi chờ. Kết quả báo qua `watchControls`. */
  learnControl(on: boolean): Promise<void>;
  virtualSignal(signal: Signal): Promise<void>;
  pickControls(): Promise<string | null>;
  exportControls(path: string): Promise<void>;
  /** Trả về số phép gán đã thêm. Ném `FileError` hoặc `ControlFileError`. */
  importControls(path: string): Promise<number>;

  /** Thư mục nhật ký và các ngày có nhật ký, mới nhất đứng đầu. */
  logDays(): Promise<[folder: string, days: string[]]>;
  /** `after` là `next` của lần đọc trước, để chỉ nhận phần mới. Ném `FileError`. */
  logCommands(day: string, after: number): Promise<LogPage>;
  logAir(day: string): Promise<AirRow[]>;
  /** Xuất CSV nhật ký phát nếu `air`, ngược lại là nhật ký lệnh. */
  exportLog(day: string, air: boolean, path: string): Promise<void>;
  /** Gói ZIP đã che tên, để gửi về sau khi thử với vMix thật. Ném `TrialError`. */
  exportTrial(path: string): Promise<void>;
  openLogFolder(): Promise<void>;
  /** Mở tài liệu người dùng bằng trình duyệt. */
  openManual(): Promise<void>;

  createPlan(name: string, date: string): Promise<void>;
  /** Trả về biên bản nhập nếu là file `.dplan`. */
  openPlan(path: string): Promise<ImportReport | null>;
  /** Không có `path` thì lưu vào file đang mở. */
  savePlan(path: string | null): Promise<void>;
  closePlan(): Promise<void>;
  /** Đọc kế hoạch con, chưa đổi gì trong kế hoạch đang mở. */
  readModule(path: string): Promise<ModuleView>;
  /** Nối kế hoạch con vừa đọc. Trả về mã cue đầu tiên của phần mới. */
  insertModule(at: number): Promise<string | null>;
  /** Trả về mã của cue vừa chèn. Ném `EditError`. */
  /** Bản mới nhất trong lõi, có thể mới hơn bản `watchPlan` vừa gửi. */
  plan(): Promise<PlanView>;
  editPlan(edit: PlanEdit): Promise<string | null>;
  /** Ném `EditError` khi đang phát và bước này đổi thứ tự cue. */
  undo(): Promise<void>;
  redo(): Promise<void>;

  recovery(): Promise<Recovery | null>;
  restoreRecovery(): Promise<void>;
  discardRecovery(): Promise<void>;
  forgetRecent(path: string): Promise<void>;

  /** Hộp thoại chọn file của Windows. `null` nếu người dùng hủy. */
  pickOpen(): Promise<string | null>;
  pickSave(name: string, extension: string): Promise<string | null>;
  exportHtml(path: string, pictures: boolean): Promise<void>;
  exportCsv(path: string, options: CsvOptions): Promise<void>;
  openExported(): Promise<void>;

  pickMock(): Promise<string | null>;
  /** Trả về số ảnh thu nhỏ đi kèm. */
  saveMock(path: string): Promise<number>;
  loadMock(path: string): Promise<void>;
  /** Ra khỏi Mock Mode và nối lại máy vMix dùng lần trước. */
  goLive(): Promise<void>;
}
