import type { LucideIcon } from "lucide-react";
import type { CueItem } from "./bindings/CueItem";
import { findFunction } from "./commands";
import {
  BusIcon,
  CategoryIcon,
  CubeIcon,
  CutIcon,
  DurationIcon,
  FadeIcon,
  FadeToBlackIcon,
  FlyIcon,
  FunctionIcon,
  HttpRequestIcon,
  LayerIcon,
  LineBreakIcon,
  ListIcon,
  LoopIcon,
  MergeIcon,
  MutedIcon,
  NextCueIcon,
  OutputIcon,
  OverlayIcon,
  PauseIcon,
  PlayIcon,
  PreviewIcon,
  PreviousCueIcon,
  ProgramIcon,
  RecordIcon,
  RestartIcon,
  SlideIcon,
  SoloIcon,
  StingerIcon,
  StreamIcon,
  TextLabelIcon,
  UnmutedIcon,
  VolumeIcon,
  WipeIcon,
  ZoomEffectIcon,
} from "./icons";

/** Xét theo thứ tự, mẫu khớp đầu tiên được dùng. */
const RULES: [RegExp, LucideIcon][] = [
  [/^Cut/, CutIcon],
  [/^FadeToBlack/, FadeToBlackIcon],
  [/^Fade/, FadeIcon],
  [/^Merge/, MergeIcon],
  [/^Cube/, CubeIcon],
  [/^Fly/, FlyIcon],
  [/^(Cross)?Zoom/, ZoomEffectIcon],
  [/Wipe/, WipeIcon],
  [/Slide/, SlideIcon],
  [/^Stinger/, StingerIcon],
  [/^Overlay/, OverlayIcon],
  [/^PreviewInput/, PreviewIcon],
  [/^ActiveInput/, ProgramIcon],
  [/Countdown/, DurationIcon],
  [/^Next/, NextCueIcon],
  [/^Previous/, PreviousCueIcon],
  [/PlayList|VideoList|SelectIndex/, ListIcon],
  [/^(Play|QuickPlay)/, PlayIcon],
  [/^Pause/, PauseIcon],
  [/^Restart/, RestartIcon],
  [/^Loop/, LoopIcon],
  [/^AudioOff/, MutedIcon],
  [/^AudioOn/, UnmutedIcon],
  [/^AudioBus/, BusIcon],
  [/^SetVolume/, VolumeIcon],
  [/^Solo/, SoloIcon],
  [/Recording/, RecordIcon],
  [/Streaming/, StreamIcon],
  [/^SelectCategory/, CategoryIcon],
  [/^Layer/, LayerIcon],
  [/^Set(Text|Image|Color)|Title/, TextLabelIcon],
];

export function itemIcon(item: CueItem): LucideIcon {
  if (item.type === "http") return HttpRequestIcon;
  if (item.type === "text") return TextLabelIcon;
  if (item.type === "lineBreak") return LineBreakIcon;
  const rule = RULES.find(([pattern]) => pattern.test(item.function));
  if (rule) return rule[1];
  return findFunction(item.function)?.group === "output" ? OutputIcon : FunctionIcon;
}
