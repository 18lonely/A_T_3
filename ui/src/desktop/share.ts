import type { Cue } from "../shared/bindings/Cue";
import type { PlanView } from "../shared/bindings/PlanView";

/** Dùng lại đối tượng cũ của các phần không đổi, để timeline chỉ vẽ lại dòng vừa sửa. */
export function shareCues(old: PlanView | null, next: PlanView): PlanView {
  if (!old?.plan || !next.plan) return next;
  const reuse = <T>(old: T, next: T) => (JSON.stringify(old) === JSON.stringify(next) ? old : next);
  const before = new Map<string, Cue>(old.plan.cues.map((cue) => [cue.id, cue]));
  const cues = next.plan.cues.map((cue) => {
    const same = before.get(cue.id);
    return same ? reuse(same, cue) : cue;
  });
  return { ...next, plan: { ...next.plan, cues, overlays: reuse(old.plan.overlays, next.plan.overlays) } };
}
