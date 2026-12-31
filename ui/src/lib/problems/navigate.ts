// Problem navigation in core-provided view order, with source-file fallback.

import type { Anchor, Diagnostic, Location, SourceText, ViewProblem } from "../api/bindings";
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

/** Whether F2 and the arrows go to `problem`: information counts, but nobody has to visit it. */
export function walked(problem: ViewProblem): boolean {
  return problem.counted && problem.severity !== "Info";
}

/**
 * The counted problem, not information, after (`forward`) or before `from` in the order of the view, with wrap-around; `from` is an index
 * into `problems` (the focused row's first problem), `null` for the top of the view. `null` if none counts.
 */
export function nextProblem(problems: ViewProblem[], from: number | null, forward: boolean): ViewProblem | null {
  const counted = problems.map((p, i) => ({ p, i })).filter(({ p }) => walked(p));
  if (counted.length === 0) return null;
  if (from === null) return forward ? counted[0].p : counted[counted.length - 1].p;
  const next = forward ? counted.find(({ i }) => i > from) : [...counted].reverse().find(({ i }) => i < from);
  return (next ?? (forward ? counted[0] : counted[counted.length - 1])).p;
}

export type { Reveal } from "../api/bindings";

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

/** Whether the place of `d` in a text is known: a range of an ontology, or any other file. */
export function hasSource(d: Diagnostic): boolean {
  const at = d.locations[0];
  return at !== undefined && (at.doc === null || at.range !== null);
}

/** Shows the place of `d` in the source text of its ontology, also one that an item of a view stands for; in any other
 *  file at its line. The core finds the place by the id of the problem in the text as it is then. */
export function openSource(ws: Workspace, d: Diagnostic) {
  const at = d.locations[0];
  if (!at) return;
  if (at.doc === null) void openFile(ws, at.file, at.line);
  else ws.revealProblem({ view: { type: "Ontology", doc: at.doc }, anchor: null, ids: [d.id], file: at.file, text: { id: d.id, related: null } });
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
