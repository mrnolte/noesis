// The actions on a draft of the source editor: what was typed that the core did not place in its text.

import type { EditorView } from "@codemirror/view";
import type { Workspace } from "../shell/workspace.svelte";
import { type Draft, draftApplicable, draftRange, removeDraft } from "../source/drafts";
import { defineAction } from "./action";
import type { MenuLayout } from "./menus";

/** A draft, the editor that shows it and its window. */
export interface DraftContext {
  ws: Workspace;
  view: EditorView;
  draft: Draft;
}

export const applyDraftAgain = defineAction<DraftContext>({
  id: "draft.applyAgain",
  name: "Apply Again",
  group: "Source",
  scope: "app",
  tip: "Types the draft into the text as it is now, in place of what it deleted where that is still there",
  enabled: (c) =>
    c.view.state.readOnly
      ? "The Text Is Read-Only"
      : draftApplicable(c.draft, c.view.state) || "The Deleted Text Is No Longer There",
  run: (c) => {
    const range = draftRange(c.draft, c.view.state.doc);
    if (!range || !draftApplicable(c.draft, c.view.state)) return;
    c.view.dispatch({ changes: { ...range, insert: c.draft.text }, effects: removeDraft.of(c.draft.id), userEvent: "input" });
    c.view.focus();
  },
});

export const copyDraft = defineAction<DraftContext>({
  id: "draft.copy",
  name: "Copy",
  group: "Source",
  scope: "app",
  run: (c) => void c.ws.copyText(c.draft.text !== "" ? c.draft.text : c.draft.deleted),
});

export const discardDraft = defineAction<DraftContext>({
  id: "draft.discard",
  name: "Discard",
  group: "Source",
  scope: "app",
  run: (c) => {
    c.view.dispatch({ effects: removeDraft.of(c.draft.id) });
    c.view.focus();
  },
});

/** The actions of a draft, as its buttons show them. */
export const DRAFT_MENU: MenuLayout<DraftContext> = {
  keys: [],
  items: [applyDraftAgain, copyDraft, discardDraft],
};
