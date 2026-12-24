// Drafts: what was typed that the core did not place in its text. Each stays at its place in the editor, moved along
// with further typing, until it is applied again, copied or discarded; it never goes out by itself.

import { EditorState, StateEffect, StateField, type Extension, type Text } from "@codemirror/state";
import { Decoration, EditorView, WidgetType, type DecorationSet } from "@codemirror/view";
import type { MenuEntry } from "../shell/menu";
import { t } from "../i18n/i18n.svelte";
import { LiveWords } from "../i18n/live.svelte";

/** A draft: where it would go in the editor's text, what was typed, and what it deleted. */
export interface Draft {
  readonly id: number;
  readonly at: number;
  readonly text: string;
  readonly deleted: string;
}

/** New drafts, without their ids. */
export const addDrafts = StateEffect.define<Omit<Draft, "id">[]>();
/** The draft `id` is gone: applied again or discarded. */
export const removeDraft = StateEffect.define<number>();

/** The last draft id given; ids only tell drafts of one editor apart. */
let lastDraftId = 0;

/** The range a draft replaces in `doc` when applied again: what it deleted, if that is still right at its place; else
 *  its place, where what was typed goes in; `null` for a deletion whose text is no longer there. */
export function draftRange(draft: Draft, doc: Text): { from: number; to: number } | null {
  const { at, text, deleted } = draft;
  if (deleted !== "" && doc.sliceString(at, at + deleted.length) === deleted) return { from: at, to: at + deleted.length };
  if (deleted !== "" && at >= deleted.length && doc.sliceString(at - deleted.length, at) === deleted) {
    return { from: at - deleted.length, to: at };
  }
  return text !== "" ? { from: at, to: at } : null;
}

/** Whether `draft` can be applied again in `state`: the text takes input and `draftRange` has a place for it. */
export function draftApplicable(draft: Draft, state: EditorState): boolean {
  return !state.readOnly && draftRange(draft, state.doc) !== null;
}

const draftField = StateField.define<readonly Draft[]>({
  create: () => [],
  update(value, tr) {
    let next = tr.docChanged ? value.map((d) => ({ ...d, at: tr.changes.mapPos(d.at, -1) })) : value;
    for (const effect of tr.effects) {
      if (effect.is(addDrafts)) {
        const length = tr.state.doc.length;
        const added = effect.value.map((d) => ({ ...d, id: ++lastDraftId, at: Math.min(Math.max(d.at, 0), length) }));
        next = [...next, ...added].sort((a, b) => a.at - b.at);
      } else if (effect.is(removeDraft)) {
        next = next.filter((d) => d.id !== effect.value);
      }
    }
    return next;
  },
});

/** The drafts of `state`, in text order. */
export function draftsOf(state: EditorState): readonly Draft[] {
  return state.field(draftField, false) ?? [];
}

/** The draft `id` as `state` has it now: typing moves it; `null` once it is applied or discarded. */
export function draftIn(state: EditorState, id: number): Draft | null {
  return draftsOf(state).find((draft) => draft.id === id) ?? null;
}

/** What a draft says of itself: what was typed, or what was deleted where nothing was typed. */
export function draftLabel(draft: Draft): string {
  const short = (text: string) => {
    const chars = Array.from(text.replace(/\s+/g, " ").trim());
    if (chars.length === 0) return t("source-whitespace");
    return chars.length > 40 ? `${chars.slice(0, 40).join("")}…` : chars.join("");
  };
  return draft.text !== "" ? t("source-your-input", { text: short(draft.text) }) : t("source-deleted", { text: short(draft.deleted) });
}

/** The buttons of the draft `id` in `view`. They stay while the draft moves, so they name it by its id alone. */
export type DraftMenu = (view: EditorView, id: number) => MenuEntry[];

const words = new LiveWords();

class DraftWidget extends WidgetType {
  constructor(
    readonly draft: Draft,
    /** Whether it can be applied again now (`draftApplicable`); the buttons follow it. */
    readonly applicable: boolean,
    readonly menu: DraftMenu,
  ) {
    super();
  }
  // Id and text name a draft; `deleted` never changes, the menu is the editor's.
  eq(other: DraftWidget) {
    return other.draft.id === this.draft.id && other.draft.text === this.draft.text && other.applicable === this.applicable;
  }
  toDOM(view: EditorView) {
    const box = document.createElement("span");
    box.className = "cm-draft";
    box.dataset.draft = String(this.draft.id);
    box.setAttribute("role", "group");
    const label = document.createElement("span");
    label.className = "cm-draft-label";
    label.id = `cm-draft-${this.draft.id}`;
    box.setAttribute("aria-labelledby", label.id);
    box.append(label);
    const actions = () => this.menu(view, this.draft.id).filter((entry) => entry.kind === "item");
    const buttons = actions().map((entry) => {
      const button = document.createElement("button");
      button.type = "button";
      button.className = "cm-draft-action";
      button.onmousedown = (event) => event.preventDefault();
      button.onclick = () => entry.run();
      box.append(button);
      return button;
    });
    words.add(box, () => {
      label.textContent = draftLabel(this.draft);
      actions().forEach((entry, at) => {
        buttons[at].textContent = entry.label;
        buttons[at].title = entry.title ?? "";
        buttons[at].disabled = entry.disabled === true;
      });
    });
    return box;
  }
  destroy(dom: HTMLElement) {
    words.drop(dom);
  }
  ignoreEvent() {
    return true;
  }
}

/** The drafts and their marks, with the buttons `menu` gives each. */
export function drafts(menu: DraftMenu): Extension {
  return [
    draftField,
    EditorView.decorations.compute([draftField, "doc", EditorState.readOnly], (state): DecorationSet =>
      Decoration.set(
        state
          .field(draftField)
          .map((draft) =>
            Decoration.widget({ widget: new DraftWidget(draft, draftApplicable(draft, state), menu), side: 1 }).range(draft.at),
          ),
        true,
      ),
    ),
  ];
}
