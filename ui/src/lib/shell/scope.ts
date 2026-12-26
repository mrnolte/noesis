// Taxonomy and axiom scope settings, menus, and persistence mapping.
// The core lists entities; the UI maps document IDs to persisted paths.

import type { DocumentInfo, EntityScope, Message, ScopeMode, ScopePart } from "../api/bindings";
import type { MenuEntry } from "./menu";
import { msg, t, worded } from "../i18n/i18n.svelte";

/** What a tree or an editor shows: everything, or by ontology; `chosen` holds document ids. */
export interface ScopeSetting {
  mode: ScopeMode;
  chosen: number[];
}

export const everything = (): ScopeSetting => ({ mode: "All", chosen: [] });

const MODES: [ScopeMode, Message, Message][] = [
  ["All", msg("show-everything"), msg("scope-everything-tip")],
  ["Closure", msg("scope-closure"), msg("scope-closure-tip")],
  ["Current", msg("scope-current"), msg("scope-current-tip")],
];

/** The core's scope for `setting` with `current` as the current ontology. */
export function entityScope(setting: ScopeSetting, current: number | null): EntityScope {
  return { mode: setting.mode, current, chosen: setting.chosen };
}

/** The ontologies shown as chosen: another mode keeps its choice for going back to it, but shows none. */
export function shownChosen(setting: ScopeSetting): number[] {
  return setting.mode === "Chosen" ? setting.chosen : [];
}

/** The setting with `doc` chosen or not, from what is shown: the mode becomes the chosen one. */
export function toggled(setting: ScopeSetting, doc: number): ScopeSetting {
  const shown = shownChosen(setting);
  return { mode: "Chosen", chosen: shown.includes(doc) ? shown.filter((d) => d !== doc) : [...shown, doc] };
}

/** Where the pointer was pressed last: the popup that a menu entry opens appears there. */
export const pointer = { x: 0, y: 0 };
if (typeof window !== "undefined") {
  window.addEventListener(
    "pointerdown",
    (event) => {
      pointer.x = event.clientX;
      pointer.y = event.clientY;
    },
    true,
  );
}

/** The menu entries that set a filter: the modes, and „Choose Ontologies…“, which `choose` opens as a popup of its own
 *  (also when the mode is already chosen, to change the ontologies). */
export function scopeMenu(heading: string, setting: ScopeSetting, set: (next: ScopeSetting) => void, choose: () => void, disabled = false): MenuEntry[] {
  return [
    { kind: "heading", label: heading },
    ...MODES.map(([mode, label, title]): MenuEntry => ({
      kind: "item",
      label: worded(label),
      title: worded(title),
      checked: setting.mode === mode ? "●" : "",
      run: () => set({ mode, chosen: setting.chosen }),
    })),
    {
      kind: "item",
      label: t("scope-choose"),
      title: t("scope-choose-tip"),
      checked: setting.mode === "Chosen" ? "●" : "",
      disabled,
      keepOpen: true,
      run: choose,
    },
  ];
}

/** Whether `setting` leaves something out. */
export function filters(setting: ScopeSetting): boolean {
  return setting.mode !== "All";
}

/** What a filter shows, in a few words, for the indicator. */
export function scopeLabel(setting: ScopeSetting, name: (doc: number) => string): string {
  if (setting.mode === "Current") return t("ontology-current");
  if (setting.mode === "Closure") return t("scope-is-closure");
  if (setting.mode === "Chosen") return setting.chosen.length === 1 ? name(setting.chosen[0]) : t("scope-is-chosen", { count: setting.chosen.length });
  return t("scope-is-everything");
}

const MODE_NAMES: ScopeMode[] = ["All", "Closure", "Current", "Chosen"];

/** The setting saved as `part`: chosen ontologies by their key, found again among `documents`; `null` for none. */
export function scopeFrom(part: ScopePart | null | undefined, documents: DocumentInfo[]): ScopeSetting | null {
  if (!part) return null;
  const mode = MODE_NAMES.find((m) => m === part.mode) ?? "All";
  const chosen = (part.chosen ?? []).flatMap((path) => documents.filter((d) => d.key === path).map((d) => d.id));
  return { mode, chosen };
}

/** `setting` for the saved state. */
export function scopeTo(setting: ScopeSetting, documents: DocumentInfo[]): ScopePart {
  return {
    mode: setting.mode,
    chosen: setting.chosen.flatMap((id) => documents.filter((d) => d.id === id).map((d) => d.key)),
  };
}
