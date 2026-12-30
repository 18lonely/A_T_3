// Bộ icon của RecMedia Director, đặt tên theo chức năng (mục 16.4 của tài liệu BA).
// Mọi màn hình lấy icon từ đây, không nhập thẳng từ thư viện.
// Nét 1,75 và cỡ mặc định đặt trong styles.css.

// Kế hoạch
export {
  FilePlus as NewPlanIcon,
  FolderOpen as OpenIcon,
  Save as SaveIcon,
  ListPlus as AppendIcon,
  ClipboardList as ShowInfoIcon,
  Share as ExportIcon,
  Settings as SettingsIcon,
  ScrollText as LogIcon,
  GripVertical as DragIcon,
  Pencil as EditIcon,
  Copy as DuplicateIcon,
  Trash2 as DeleteIcon,
  Search as SearchIcon,
  X as ClearIcon,
  Timer as DurationIcon,
  ChevronRight as GroupIcon,
  ChevronDown as MenuOpenIcon,
  EllipsisVertical as MoreIcon,
  Plus as AddIcon,
  ArrowUp as MoveUpIcon,
  ArrowDown as MoveDownIcon,
  ArrowUpToLine as MoveTopIcon,
  ArrowDownToLine as MoveBottomIcon,
  Undo2 as UndoIcon,
  Redo2 as RedoIcon,
  Check as DoneIcon,
  ListChecks as PreflightIcon,
  CircleHelp as UnknownIcon,
  Table2 as TableViewIcon,
  Rows3 as ListViewIcon,
  FileText as RecentIcon,
  ArrowRight as ContinueIcon,
  Power as QuitIcon,
} from "lucide-react";

// Phát chương trình
export {
  Play as PlayIcon,
  Pause as PauseIcon,
  Square as StopIcon,
  ChevronsRight as GoIcon,
  Hourglass as WaitGoIcon,
  Repeat as LoopIcon,
  AlarmClock as ScheduleIcon,
  Coffee as StayAwakeIcon,
  RotateCcw as RestartIcon,
  ListRestart as RewindAllIcon,
  SkipBack as PreviousCueIcon,
  SkipForward as NextCueIcon,
} from "lucide-react";

// vMix
export {
  MonitorPlay as VmixIcon,
  Scissors as CutIcon,
  Blend as FadeIcon,
  Eye as PreviewIcon,
  Radio as ProgramIcon,
  Layers as OverlayIcon,
  Tags as CategoryIcon,
  Zap as ManualIcon,
  VolumeX as MutedIcon,
  Volume2 as UnmutedIcon,
  CircleDot as RecordIcon,
  Cast as StreamIcon,
  Globe as HttpRequestIcon,
  SeparatorHorizontal as LineBreakIcon,
  Type as TextLabelIcon,
  FlaskConical as MockModeIcon,
  ImageOff as NoPictureIcon,
  RefreshCw as RefreshIcon,
  Plug as ConnectIcon,
  Unplug as DisconnectIcon,
  Box as CubeIcon,
  Send as FlyIcon,
  Expand as ZoomEffectIcon,
  Merge as MergeIcon,
  Volume1 as VolumeIcon,
  Route as BusIcon,
  Headphones as SoloIcon,
  Clapperboard as OutputIcon,
  Moon as FadeToBlackIcon,
  Projector as ExternalIcon,
  Disc3 as MultiCorderIcon,
  Fullscreen as FullscreenIcon,
  Layers2 as LayerIcon,
  ListVideo as ListIcon,
  CodeXml as FunctionIcon,
} from "lucide-react";

// Nhóm input
export {
} from "lucide-react";

// Thiết bị, điều khiển từ xa
export {
  Cctv as PtzIcon,
  History as ReplayIcon,
  ArrowLeftRight as SwapIcon,
  FastForward as FastForwardIcon,
  Rewind as FastBackwardIcon,
  Grid2x2 as QuadIcon,
  SkipForward as NowIcon,
  SlidersVertical as MixerIcon,
  Piano as MidiIcon,
  Gamepad2 as JoystickIcon,
  ScanFace as FaceTrackingIcon,
  Lightbulb as TallyLightIcon,
  House as HomeIcon,
  ArrowUp as ArrowIcon,
  BookmarkPlus as StoreIcon,
  Download as ImportIcon,
  Upload as ExportFileIcon,
  Ear as LearnIcon,
  RadioTower as TallyOutIcon,
  ZoomIn as ZoomInIcon,
  ZoomOut as ZoomOutIcon,
  Pin as KeepIcon,
  PinOff as UnkeepIcon,
  Tablet as TabletIcon,
  LayoutGrid as CueIcon,
  Undo as QuickReplayIcon,
  QrCode as QrIcon,
  Lock as PinIcon,
  Trophy as ScoreIcon,
  Newspaper as TickerIcon,
} from "lucide-react";

// Giao diện
export {
  Sun as LightThemeIcon,
  Moon as DarkThemeIcon,
  TriangleAlert as WarningIcon,
  LoaderCircle as BusyIcon,
  Keyboard as ShortcutsIcon,
  AppWindow as WindowIcon,
  BookOpen as HelpIcon,
} from "lucide-react";

// Ba kiểu chuyển cảnh không có hình hợp nghĩa trong Lucide, vẽ theo cùng lưới 24 và cùng nét.
import { AudioLines, Captions, createLucideIcon, Film, Image, Shapes, Video } from "lucide-react";

/** Icon của từng nhóm input. */
export const GROUP_ICONS = {
  camera: Video,
  video: Film,
  slides: Image,
  graphics: Captions,
  audio: AudioLines,
  other: Shapes,
};

/** Nút phát quay ngược lại, cho phát lùi. */
export const PlayBackwardIcon = createLucideIcon("play-backward", [
  ["path", { d: "M19 5a2 2 0 0 0-3.008-1.728l-11.997 6.998a2 2 0 0 0-.003 3.458l12 7A2 2 0 0 0 19 19z", key: "p" }],
]);

/** Hình mới quét từ trái sang, đẩy đường ranh qua khung. */
export const WipeIcon = createLucideIcon("wipe", [
  ["rect", { x: "3", y: "5", width: "18", height: "14", rx: "2", key: "f" }],
  ["path", { d: "M10 5v14", key: "e" }],
  ["path", { d: "M13.5 12H18", key: "l" }],
  ["path", { d: "m16 9.5 2.5 2.5-2.5 2.5", key: "a" }],
]);

/** Hai khung hình nối đuôi nhau trượt sang. */
export const SlideIcon = createLucideIcon("slide", [
  ["path", { d: "M8 5H4a2 2 0 0 0-2 2v10a2 2 0 0 0 2 2h4", key: "o" }],
  ["rect", { x: "11", y: "5", width: "11", height: "14", rx: "2", key: "n" }],
  ["path", { d: "M4.5 12H8", key: "l" }],
  ["path", { d: "m6.5 10 2 2-2 2", key: "a" }],
]);

/** Khung hình với vệt sao bay ngang, che lúc đổi cảnh. */
export const StingerIcon = createLucideIcon("stinger", [
  ["path", { d: "M21 13v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2h7", key: "f" }],
  ["path", { d: "m18 2.5 1.2 2.8L22 6.5l-2.8 1.2L18 10.5l-1.2-2.8L14 6.5l2.8-1.2z", key: "s" }],
  ["path", { d: "m7 15 6-5", key: "t" }],
]);
