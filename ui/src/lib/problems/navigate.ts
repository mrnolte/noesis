// Problem navigation in core-provided view order, with source-file fallback.

import type { Anchor, Location, ViewProblem, ViewRef } from "../api/bindings";
import { openFile } from "../popup/links";
import type { Workspace } from "../shell/workspace.svelte";

/** The key that names an item of a view for a problem: the anchor without its severity. */
export function anchorKey(anchor: Anchor): string {
  switch (anchor.type) {
    case "Row":
      return `row:${anchor.axiom.doc}:${anchor.axiom.key}`;
    case "Prefix":
      return `prefix:${anchor.doc}:${anchor.name}`;
    case "Header":
      return `header:${anchor.doc}:${anchor.field}`;
    case "Entity":
      return `entity:${anchor.doc}:${anchor.iri}`;
    case "Document":
      return `document:${anchor.doc}`;
  }
}

/**
 * The counted problem after (`forward`) or before `from` in the order of the view, with wrap-around; `from` is an index
 * into `problems` (the focused row's first problem), `null` for the top of the view. `null` if none counts.
 */
export function nextProblem(problems: ViewProblem[], from: number | null, forward: boolean): ViewProblem | null {
  const counted = problems.map((p, i) => ({ p, i })).filter(({ p }) => p.counted);
  if (counted.length === 0) return null;
  if (from === null) return forward ? counted[0].p : counted[counted.length - 1].p;
  const next = forward ? counted.find(({ i }) => i > from) : [...counted].reverse().find(({ i }) => i < from);
  return (next ?? (forward ? counted[0] : counted[counted.length - 1])).p;
}

/** What a place asks the tab to show: the problem, and the diagnostics at it for the popup. */
export interface Reveal {
  view: ViewRef;
  anchor: Anchor | null;
  /** The diagnostics the popup shows pinned. */
  ids: string[];
  /** The file of the place: the tab shows it as text if its view does not know the entity. */
  file: string | null;
}

/** Opens the place `location` of a diagnostic: in the view it is edited in and at its anchor, else its file as text. */
export function openLocation(ws: Workspace, location: Location, ids: string[] = []) {
  if (location.view !== null) {
    ws.revealProblem({ view: location.view, anchor: location.anchor, ids, file: location.file });
    return;
  }
  openFile(ws, location.file);
}
