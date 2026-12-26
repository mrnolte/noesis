// Problem navigation in core-provided view order, with source-file fallback.

import type { Anchor, Diagnostic, Location, ViewProblem, ViewRef } from "../api/bindings";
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
  /** The place is in the source text of the view's ontology: the tab shows its source, there. */
  text: SourceText | null;
}

/** A place in a source text, named by its problem: the core finds it in the latest text. */
export interface SourceText {
  /** The problem. */
  id: string;
  /** Which of its related places; `null` for where the problem itself is. */
  related: number | null;
}

/** A place on its way to the tab that shows it. */
export type Pending<T> = T & {
  /** The id of the tab. */
  tab: string;
};

/** Opens the place `location` of the problem `d`: a place in the text of an ontology that no item of a view stands
 *  for in its source, any other in the view it is edited in and at its anchor, else its file as text at its line. */
export function openLocation(ws: Workspace, location: Location, d: Diagnostic | null) {
  const ids = d ? [d.id] : [];
  const text = d ? textOf(d, location) : null;
  if (text && location.doc !== null) {
    ws.revealProblem({ view: { type: "Ontology", doc: location.doc }, anchor: null, ids, file: location.file, text });
  } else if (location.view !== null) {
    ws.revealProblem({ view: location.view, anchor: location.anchor, ids, file: location.file, text: null });
  } else void openFile(ws, location.file, location.line);
}

/** Which place of `d` `location` is, if it is one in a source text that no item of a view stands for. */
function textOf(d: Diagnostic, location: Location): SourceText | null {
  const range = location.range;
  if (range === null || (location.anchor !== null && location.anchor.type !== "Document")) return null;
  const same = (other: Location | undefined) =>
    other?.doc === location.doc && other.range?.start === range.start && other.range.end === range.end;
  if (same(d.locations[0])) return { id: d.id, related: null };
  const related = d.related.findIndex(same);
  return related < 0 ? null : { id: d.id, related };
}
