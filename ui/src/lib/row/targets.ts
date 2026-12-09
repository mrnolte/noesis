// Names of the OWL 2 profiles and the text of language targets, for the metrics
// and the Language window alike.

import type { TargetDto } from "../api/bindings";

/** The profiles as the core names them, with their titles, in the order DL, EL, QL, RL. */
export const PROFILE_TITLES: Record<string, string> = {
  DL: "OWL 2 DL",
  EL: "OWL 2 EL",
  QL: "OWL 2 QL",
  RL: "OWL 2 RL",
};

/** The targets as a pill shows them (`EL, ALC`); `null` for none. */
export function targetsText(targets: TargetDto[]): string | null {
  return targets.length === 0 ? null : targets.map((t) => t.text).join(", ");
}
