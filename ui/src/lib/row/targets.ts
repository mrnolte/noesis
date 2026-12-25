// Names of the OWL 2 profiles and the text of language targets, for the metrics
// and the Language window alike.

import { commands, type TargetDto, type TargetSide } from "../api/bindings";
import { call } from "../api/core";

/** The profiles as the core names them, with their titles, in the order DL, EL, QL, RL. */
export const PROFILE_TITLES: Record<string, string> = {
  DL: "OWL 2 DL",
  EL: "OWL 2 EL",
  QL: "OWL 2 QL",
  RL: "OWL 2 RL",
};

/** Whether two sides have the same targets, in any order. */
export const alike = (a: string[], b: string[]) => a.length === b.length && a.every((target) => b.includes(target));

/** The targets as a pill shows them (`EL, ALC`); `null` for none. */
export function targetsText(targets: TargetDto[]): string | null {
  return targets.length === 0 ? null : targets.map((t) => t.text).join(", ");
}

/** Sets `targets`, chosen while they were `expected`, on `side` of `doc`; the targets there are instead, if nothing was
 *  written for that. */
export async function writeTargets(doc: number, side: TargetSide, targets: string[], expected: string[]): Promise<string[] | null> {
  const set = await call(commands.setLanguageTargets(doc, side, expected, targets));
  return set.type === "Changed" ? set.current : null;
}
