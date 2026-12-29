import type { Input } from "./bindings/Input";
import type { MixerSetup } from "./bindings/MixerSetup";
import type { MixerView } from "./bindings/MixerView";
import type { Strip } from "./bindings/Strip";
import type { VmixState } from "./bindings/VmixState";
import type { VolumeGroup } from "./bindings/VolumeGroup";
import { findInput } from "./commands";
import { fold } from "./format";
import { t } from "./i18n";

/** Một dải trên mixer, đã ghép trạng thái của vMix với phần app giữ. */
export interface StripModel {
  /** Mã dùng để ghim: `bus:A`, `input:<khóa>`, `group:<mã>`. */
  id: string;
  strip: Strip;
  name: string;
  /** Số input, để đối chiếu với vMix. */
  number: number | null;
  level: number;
  /** App đang giữ dải này ở mức 0. */
  off: boolean;
  /** Mute của chính vMix. */
  muted: boolean;
  tally: Input["tally"];
  /** Các dải có đồng hồ mức gộp vào đây. */
  meters: string[];
  /** Chỉ có ở nhóm. */
  group: { members: Input[]; heard: Input[]; missing: number } | null;
}

export const busName = (bus: string) => (bus === "M" ? t("mixer-master") : t("mixer-bus", { bus }));

const heard = (input: Input) => input.muted === false && (input.volume ?? 0) > 0;

function inputStrip(input: Input, off: ReadonlySet<string>): StripModel {
  const id = `input:${input.key}`;
  return {
    id,
    strip: { type: "input", key: input.key },
    name: input.title,
    number: input.number,
    level: input.volume ?? 0,
    off: off.has(id),
    muted: input.muted === true,
    tally: input.tally,
    meters: [id],
    group: null,
  };
}

function groupStrip(group: VolumeGroup, inputs: Input[], off: ReadonlySet<string>): StripModel {
  const found = group.members.map((ref) => findInput(inputs, ref));
  const members = found.filter((input) => input !== undefined).filter((input) => input.volume !== null);
  const ids = members.map((input) => `input:${input.key}`);
  const on = members.filter((input) => !off.has(`input:${input.key}`));
  return {
    id: `group:${group.id}`,
    strip: { type: "group", id: group.id },
    name: group.name,
    number: null,
    // Cùng cách tính với lõi: mức của thành viên to nhất.
    level: Math.max(0, ...on.map((input) => input.volume ?? 0)),
    off: members.length > 0 && on.length === 0,
    muted: false,
    tally: members.some((input) => input.tally === "program") ? "program" : "off",
    meters: ids,
    group: { members, heard: members.filter(heard), missing: group.members.length - members.length },
  };
}

export interface MixerModel {
  pinned: StripModel[];
  buses: StripModel[];
  groups: StripModel[];
  inputs: StripModel[];
}

/** Dải đã ghim chỉ hiện ở đầu bảng, không lặp lại bên dưới. */
export function mixerModel(vmix: VmixState, view: MixerView, setup: MixerSetup, query = ""): MixerModel {
  const off = new Set(view.off);
  const buses = vmix.buses.map(
    ({ bus, volume, muted }): StripModel => ({
      id: `bus:${bus}`,
      strip: { type: "bus", bus },
      name: busName(bus),
      number: null,
      level: volume,
      off: off.has(`bus:${bus}`),
      muted,
      tally: "off",
      meters: [`bus:${bus}`],
      group: null,
    }),
  );
  const groups = setup.groups.map((group) => groupStrip(group, vmix.inputs, off));
  const inputs = vmix.inputs.filter((input) => input.volume !== null).map((input) => inputStrip(input, off));
  const all = new Map([...buses, ...groups, ...inputs].map((strip) => [strip.id, strip]));
  const pinned = setup.pins.map((id) => all.get(id)).filter((strip) => strip !== undefined);
  const words = fold(query).split(/\s+/).filter(Boolean);
  const rest = (list: StripModel[]) =>
    list.filter(
      ({ id, name, number }) =>
        !(setup.pins.includes(id) && words.length === 0) &&
        words.every((word) => fold(name).includes(word) || String(number) === word),
    );
  return { pinned: words.length ? [] : pinned, buses: rest(buses), groups: rest(groups), inputs: rest(inputs) };
}
