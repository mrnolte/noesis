// Taxonomy and axiom scope settings, menus, and persistence mapping.
// The core lists entities; the UI maps document IDs to persisted paths.

import type { DocumentInfo, EntityScope, ScopeMode, ScopePart } from "../api/bindings";
import type { MenuEntry } from "./menu";

/** What a tree or an editor shows: everything, or by ontology; `chosen` holds document ids. */
export interface ScopeSetting {
  mode: ScopeMode;
  chosen: number[];
}

export const everything = (): ScopeSetting => ({ mode: "All", chosen: [] });

const MODES: [ScopeMode, string, string][] = [
  ["All", "Show Everything", "Everything that occurs anywhere"],
  ["Closure", "Import Closure of Current Ontology", "Only what the current ontology and its imports declare"],
  ["Current", "Current Ontology Only", "Only what the current ontology declares itself"],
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
      label,
      title,
      checked: setting.mode === mode ? "●" : "",
      run: () => set({ mode, chosen: setting.chosen }),
    })),
    {
      kind: "item",
      label: "Choose Ontologies…",
      title: "Only what the ontologies you choose declare",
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
  if (setting.mode === "Current") return "Current Ontology";
  if (setting.mode === "Closure") return "Import Closure";
  if (setting.mode === "Chosen") return setting.chosen.length === 1 ? name(setting.chosen[0]) : `${setting.chosen.length} Ontologies`;
  return "Everything";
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
