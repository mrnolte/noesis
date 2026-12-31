// Core ranges become source highlighting, fold metadata and diagnostic underlines.
// Viewport responses replace their range while preserving decorations outside it.

import { RangeSet, StateEffect, StateField, type ChangeDesc, type Extension, type Text } from "@codemirror/state";
import { Decoration, EditorView, hoverTooltip, type DecorationSet, type Tooltip } from "@codemirror/view";
import { foldService } from "@codemirror/language";
import type { BrokenDto, HighlightDto, ProblemMark, RangeDto } from "../api/bindings";
import { t, worded } from "../i18n/i18n.svelte";
import { live } from "../i18n/live.svelte";
import { classOf } from "../problems/anchors";

/** The CSS class of a tree-sitter capture: the theme knows a few families. */
export function captureClass(capture: string): string | null {
  const head = capture.split(".")[0];
  if (capture.startsWith("string.special") || capture.includes("url") || capture === "iri") return "cm-iri";
  switch (head) {
    case "keyword":
    case "operator":
      return "cm-kw";
    case "string":
      return "cm-str";
    case "comment":
      return "cm-com";
    case "number":
    case "boolean":
    case "constant":
      return "cm-num";
    case "punctuation":
      return "cm-punct";
    case "type":
    case "namespace":
    case "module":
      return "cm-ns";
    case "variable":
    case "function":
    case "property":
    case "label":
    case "tag":
    case "attribute":
      return "cm-name";
    default:
      return null;
  }
}

/** Decorations of a part of the text: of `from`..`to`, or of the whole text without them. */
export interface Part {
  version: number;
  highlights: HighlightDto[];
  folds: RangeDto[];
  broken: BrokenDto[];
  /** The ranges with problems, without information. */
  problems?: ProblemMark[];
  /** From the blocks around the part while the text is mapped; the first final part replaces all of them. */
  provisional?: boolean;
  from?: number;
  to?: number;
}

/** The part of a text of `length` to ask for when `viewport` shows: one more viewport above and below. */
export function requestRange(viewport: { from: number; to: number }, length: number): { from: number; to: number } {
  const size = Math.max(0, viewport.to - viewport.from);
  return { from: Math.max(0, viewport.from - size), to: Math.min(length, viewport.to + size) };
}

/** `part` over what is known (`old`, mapped through the edits since): in its range the new, outside the old. */
function merge(old: Part | null, part: Part): Part {
  if (old === null || part.from === undefined || part.to === undefined) return part;
  const { from, to } = part;
  const outside = (r: { from: number; to: number }) => r.to <= from || r.from >= to;
  return {
    ...part,
    highlights: [...old.highlights.filter(outside), ...part.highlights],
    folds: [...old.folds.filter(outside), ...part.folds],
    broken: [...old.broken.filter((b) => outside(b.range)), ...part.broken],
    problems: [...(old.problems ?? []).filter(outside), ...(part.problems ?? [])],
  };
}

/** `part` with its ranges where `changes` move them; a range the changes delete goes. Every range of a part maps the
 *  same way, so folds, broken regions and problems never stand where the text was before. */
function mapPart(part: Part, changes: ChangeDesc): Part {
  if (changes.empty) return part;
  const map = <R extends { from: number; to: number }>(r: R): R | null => {
    const from = changes.mapPos(r.from, 1);
    const to = Math.max(from, changes.mapPos(r.to, -1));
    return r.from < r.to && from >= to ? null : { ...r, from, to };
  };
  const kept = <R>(items: (R | null)[]) => items.filter((r): r is R => r !== null);
  return {
    ...part,
    highlights: kept(part.highlights.map(map)),
    folds: kept(part.folds.map(map)),
    broken: kept(
      part.broken.map((b) => {
        const region = map(b.region);
        const range = map(b.range);
        return region === null || range === null ? null : { ...b, range, region };
      }),
    ),
    problems: part.problems && kept(part.problems.map(map)),
    from: part.from === undefined ? undefined : changes.mapPos(part.from, 1),
    to: part.to === undefined ? undefined : Math.max(changes.mapPos(part.from ?? 0, 1), changes.mapPos(part.to, -1)),
  };
}

export const setPart = StateEffect.define<Part>();

/** The decorations of `part` in `doc`; ranges beyond the text (an older answer) are dropped. */
export function build(doc: Text, part: Part): DecorationSet {
  const marks = [];
  const length = doc.length;
  for (const h of part.highlights) {
    const cls = captureClass(h.capture);
    if (cls && h.from < h.to && h.to <= length) marks.push(Decoration.mark({ class: cls }).range(h.from, h.to));
  }
  for (const b of part.broken) {
    let { from, to } = b.range;
    if (to <= from) to = Math.min(length, from + 1);
    if (from >= length) from = Math.max(0, length - 1);
    if (from < to && to <= length) {
      marks.push(Decoration.mark({ class: "cm-broken" }).range(from, to));
    }
  }
  for (const m of part.problems ?? []) {
    const cls = classOf(m.severity);
    let { from, to } = m;
    // Empty lines have no span. Give the line itself the same problem anchor for keyboard actions.
    if (from === to && from <= length && doc.lineAt(from).length === 0) {
      marks.push(Decoration.line({ attributes: { "data-problems": m.ids.join(" ") } }).range(from));
      continue;
    }
    if (to <= from) to = Math.min(length, from + 1);
    if (cls && from < to && to <= length) {
      marks.push(Decoration.mark({ class: cls, attributes: { "data-problems": m.ids.join(" ") } }).range(from, to));
    }
  }
  return Decoration.set(marks, true);
}

/** The state of the decorations: the last part the core sent, mapped through later edits. */
export const decorationField = StateField.define<{ part: Part | null; set: DecorationSet }>({
  create: () => ({ part: null, set: Decoration.none }),
  update(value, tr) {
    let next = { part: value.part && mapPart(value.part, tr.changes), set: value.set.map(tr.changes) };
    for (const effect of tr.effects) {
      if (!effect.is(setPart)) continue;
      const part = effect.value;
      // A provisional answer late, after the mapped text's: the final decorations stay.
      if (part.provisional && next.part && !next.part.provisional) continue;
      // The whole text, or the first final part after provisional ones: what was there goes, also outside the part.
      if (part.from === undefined || part.to === undefined || (next.part?.provisional && !part.provisional)) {
        next = { part, set: build(tr.state.doc, part) };
      } else {
        // The old marks outside the part stay (mapped through the edits); inside, the part's.
        const { from, to } = part;
        const kept = next.set.update({ filter: (f, t) => t <= from || f >= to });
        next = { part: merge(next.part, part), set: RangeSet.join([kept, build(tr.state.doc, part)]) };
      }
    }
    return next;
  },
  provide: (field) => EditorView.decorations.from(field, (value) => value.set),
});

/** Folding from the core's ranges: a range that starts on a line folds from that line's end. */
export function folds(): Extension {
  return foldService.of((state, lineStart, lineEnd) => {
    const part = state.field(decorationField, false)?.part;
    if (!part) return null;
    for (const fold of part.folds) {
      if (fold.from >= lineStart && fold.from <= lineEnd && fold.to > lineEnd && fold.to <= state.doc.length) {
        return { from: lineEnd, to: fold.to };
      }
    }
    return null;
  });
}

/** The message of a broken region in a popup when the pointer is over its underline. */
export function brokenTooltips(): Extension {
  return hoverTooltip(brokenTooltip);
}

/** The popup of the broken region at `pos`; `null` where there is none. */
export function brokenTooltip(view: EditorView, pos: number): Tooltip | null {
  const part = view.state.field(decorationField, false)?.part;
  const broken = part?.broken.find((b) => pos >= b.region.from && pos <= Math.max(b.region.to, b.range.to + 1));
  if (!broken) return null;
  return {
    pos: broken.range.from,
    end: broken.range.to,
    above: true,
    create: () => {
      const dom = document.createElement("div");
      dom.className = "cm-problem";
      // Of the text as it is now: lines may have come or gone since the core's answer.
      const { doc } = view.state;
      const line = String(doc.lineAt(Math.min(broken.range.from, doc.length)).number);
      return { dom, destroy: live(() => (dom.textContent = t("source-line", { what: worded(broken.message), line }))) };
    },
  };
}
