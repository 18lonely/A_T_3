import type { DragEvent } from "react";

const CUE = "application/x-rmd-cue";
const INPUT = "application/x-rmd-input";
type Kind = "cue" | "input";
const TYPES: Record<Kind, string> = { cue: CUE, input: INPUT };

export function startDrag(event: DragEvent, kind: Kind, id: string) {
  event.dataTransfer.setData(TYPES[kind], id);
  event.dataTransfer.effectAllowed = kind === "cue" ? "move" : "copy";
}

/** Trong lúc kéo chỉ đọc được loại, nội dung chỉ đọc được khi thả. */
export const dragKind = (event: DragEvent): Kind | null =>
  event.dataTransfer.types.includes(CUE) ? "cue" : event.dataTransfer.types.includes(INPUT) ? "input" : null;

export const dropped = (event: DragEvent, kind: Kind) => event.dataTransfer.getData(TYPES[kind]);

/** Mã khi kéo một mục của Video List thay vì cả input. `number` tính từ 1. */
export const itemId = (key: string, number: number) => `${key}\n${number}`;
export function parseInputId(id: string): { key: string; number: number | null } {
  const [key = "", number] = id.split("\n");
  return { key, number: number === undefined ? null : Number(number) };
}

/** Con trỏ đang ở nửa dưới của phần tử. */
export function lowerHalf(event: DragEvent): boolean {
  const box = event.currentTarget.getBoundingClientRect();
  return event.clientY > box.top + box.height / 2;
}

/** Vị trí đích sau khi đã nhấc phần tử ở `from` ra khỏi danh sách. */
export const landing = (from: number, over: number, below: boolean) => {
  const at = over + (below ? 1 : 0);
  return from < at ? at - 1 : at;
};
