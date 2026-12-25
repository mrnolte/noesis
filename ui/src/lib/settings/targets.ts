// The language targets of single ontologies in the settings dialog: an entry for each file, with two sides.

import type { SettingValueDto, TargetSide } from "../api/bindings";
import { t } from "../i18n/i18n.svelte";

export const TARGETS = "language.target";

/** The targets of the ontology and of its imports closure. */
export interface Targets {
  Ontology: string[];
  Closure: string[];
}
export const SIDES: TargetSide[] = ["Ontology", "Closure"];

export const sideTitle = (side: TargetSide) => t(side === "Ontology" ? "kind-ontology" : "language-closure");

/** Whether two sides have the same targets, in any order. */
export const alike = (a: string[], b: string[]) => a.length === b.length && a.every((target) => b.includes(target));

/** The sides `value` sets; one it leaves as it is, or that there is no value for, is missing. */
export function sidesOf(value: SettingValueDto | null): Partial<Targets> {
  if (value?.type !== "Targets") return {};
  const { ontology, closure } = value.value;
  return { ...(ontology && { Ontology: ontology }), ...(closure && { Closure: closure }) };
}

/** A change of the sides given; the others stay as the file has them. */
export const changeOfSides = ({ Ontology, Closure }: Partial<Targets>): SettingValueDto => ({ type: "Targets", value: { ontology: Ontology ?? null, closure: Closure ?? null } });

/** `value`, the targets of an entry, in words. */
export function targetsWords(value: SettingValueDto | null): string {
  const sides = sidesOf(value);
  return SIDES.map((side) => `${sideTitle(side)}: ${(sides[side] ?? []).join(", ") || t("language-targets-none")}`).join("; ");
}
