// The ranges of the source text the core did not take: marked until it takes them, moved along with further typing.

import type { Message } from "../api/bindings";
import { StateEffect, StateField, type EditorState, type Extension, type Range } from "@codemirror/state";
import { Decoration, EditorView, WidgetType, hoverTooltip, type DecorationSet } from "@codemirror/view";
import type { Untaken } from "./input";
import { t, worded } from "../i18n/i18n.svelte";
import { live } from "../i18n/live.svelte";

/** New ranges not taken and why, or `null`: the core took the input. */
export const setUntaken = StateEffect.define<{ ranges: Untaken[]; reason: Message } | null>();

/** Where text was deleted: a thin mark between the characters around it. */
class Gap extends WidgetType {
  eq() {
    return true;
  }
  toDOM() {
    const span = document.createElement("span");
    span.className = "cm-not-taken-gap";
    return span;
  }
}

const mark = Decoration.mark({ class: "cm-not-taken" });
const gap = Decoration.widget({ widget: new Gap(), side: 1 });

type Marks = { decorations: DecorationSet; reason: Message | null };

const untakenField = StateField.define<Marks>({
  create: () => ({ decorations: Decoration.none, reason: null }),
  update(value, tr) {
    let next: Marks = tr.docChanged ? { ...value, decorations: value.decorations.map(tr.changes) } : value;
    for (const effect of tr.effects) {
      if (!effect.is(setUntaken)) continue;
      if (effect.value === null) {
        next = { decorations: Decoration.none, reason: null };
        continue;
      }
      const length = tr.state.doc.length;
      const ranges: Range<Decoration>[] = effect.value.ranges
        .map((r) => ({ from: Math.min(r.from, length), to: Math.min(r.to, length) }))
        .map((r) => (r.from < r.to ? mark.range(r.from, r.to) : gap.range(r.from)));
      next = { decorations: Decoration.set(ranges, true), reason: effect.value.reason };
    }
    return next;
  },
  provide: (field) => EditorView.decorations.from(field, (value) => value.decorations),
});

/** The ranges marked as not taken, in the text of `state`. */
export function untakenRanges(state: EditorState): Untaken[] {
  const ranges: Untaken[] = [];
  const marks = state.field(untakenField, false);
  marks?.decorations.between(0, state.doc.length, (from, to) => void ranges.push({ from, to }));
  return ranges;
}

/** Why the marked text was not taken. */
export function untakenReason(state: EditorState): string {
  const reason = state.field(untakenField, false)?.reason;
  return reason ? worded(reason) : "";
}

/** The marks and their hover: the reason, as the other problems of the source say theirs. */
export function untaken(): Extension {
  return [
    untakenField,
    hoverTooltip((view, pos) => {
      const at = untakenRanges(view.state).find((r) => pos >= r.from && pos <= r.to);
      if (!at) return null;
      return {
        pos: at.from,
        end: at.to,
        above: true,
        create: () => {
          const dom = document.createElement("div");
          dom.className = "cm-problem";
          return { dom, destroy: live(() => (dom.textContent = t("source-not-taken-why", { why: untakenReason(view.state) }))) };
        },
      };
    }),
  ];
}
