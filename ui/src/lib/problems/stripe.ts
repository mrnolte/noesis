// Bucket counted non-Info problems by their virtual-list position; callers map folded items to headers.

import type { Severity, ViewProblem } from "../api/bindings";
import type { RailMark } from "../scroll/overlay";
import { anchorKey } from "./navigate";

const RANK: Record<Severity, number> = { Error: 0, Warning: 1, WeakWarning: 2, Info: 3 };

/** A finding may mark several places, and several annotations may share an axiom. */
export function stripeKey(problem: ViewProblem): string {
  return JSON.stringify([problem.id, anchorKey(problem.anchor), problem.value_type_path]);
}

/**
 * The marks for `problems`: `at` of each is `offset(item) / total` for the item `itemOf` names; marks that fall into
 * the same `bucket` of the bar (the bar is `total` px high and `pixels` px tall on screen) join into one of the worst
 * severity. The first problem there remains the jump target.
 */
export function stripeMarks(
  problems: ViewProblem[],
  itemOf: (problem: ViewProblem) => number | null,
  offset: (item: number) => number,
  total: number,
  pixels = 400,
): RailMark[] {
  if (total <= 0) return [];
  const buckets = new Map<number, { severity: Severity; key: string; at: number }>();
  for (const problem of problems) {
    if (!problem.counted || problem.severity === "Info") continue;
    const item = itemOf(problem);
    if (item === null) continue;
    const at = Math.min(1, Math.max(0, offset(item) / total));
    const bucket = Math.floor(at * pixels);
    const found = buckets.get(bucket);
    if (!found || RANK[problem.severity] < RANK[found.severity]) {
      buckets.set(bucket, { severity: problem.severity, key: found?.key ?? stripeKey(problem), at: found?.at ?? at });
    }
  }
  return [...buckets.values()].sort((a, b) => a.at - b.at).map((b) => ({ at: b.at, severity: b.severity, key: b.key }));
}
