// The actions on a draft of the source editor: what was typed that the core did not place in its text.

import type { EditorView } from "@codemirror/view";
import type { Workspace } from "../shell/workspace.svelte";
import { type Draft, draftApplicable, draftIn, draftRange, removeDraft } from "../source/drafts";
import { defineAction } from "./action";
import type { MenuLayout } from "./menus";
import { msg } from "../i18n/i18n.svelte";

/** The draft `id`, the editor that shows it and its window. */
export interface DraftContext {
  ws: Workspace;
  view: EditorView;
  id: number;
}

const draftNow = (c: DraftContext): Draft | null => draftIn(c.view.state, c.id);
const GONE = msg("why-draft-gone");

export const applyDraftAgain = defineAction<DraftContext>({
  id: "draft.applyAgain",
  name: msg("action-apply-again"),
  group: msg("menu-source"),
  scope: "app",
  tip: msg("tip-apply-again"),
  enabled: (c) => {
    if (c.view.state.readOnly) return msg("why-text-read-only");
    const draft = draftNow(c);
    if (draft === null) return GONE;
    return draftApplicable(draft, c.view.state) || msg("why-deleted-text-gone");
  },
  run: (c) => {
    const draft = draftNow(c);
    if (draft === null || !draftApplicable(draft, c.view.state)) return;
    const range = draftRange(draft, c.view.state.doc);
    if (!range) return;
    c.view.dispatch({ changes: { ...range, insert: draft.text }, effects: removeDraft.of(draft.id), userEvent: "input" });
    c.view.focus();
  },
});

export const copyDraft = defineAction<DraftContext>({
  id: "draft.copy",
  name: msg("action-copy"),
  group: msg("menu-source"),
  scope: "app",
  run: (c) => {
    const draft = draftNow(c);
    if (draft !== null) void c.ws.copyText(draft.text !== "" ? draft.text : draft.deleted);
  },
});

export const discardDraft = defineAction<DraftContext>({
  id: "draft.discard",
  name: msg("action-discard"),
  group: msg("menu-source"),
  scope: "app",
  run: (c) => {
    if (draftNow(c) === null) return;
    c.view.dispatch({ effects: removeDraft.of(c.id) });
    c.view.focus();
  },
});

/** The actions of a draft, as its buttons show them. */
export const DRAFT_MENU: MenuLayout<DraftContext> = {
  keys: [],
  items: [applyDraftAgain, copyDraft, discardDraft],
};
