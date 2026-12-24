// What actions act on. A place gives the context of its scope; an action that several places offer asks only for the
// part they share, so each place's context is a whole of the parts its actions need.

import type { Message, RecentProject } from "../api/bindings";
import type { Opening } from "../shell/opening.svelte";
import type { Tab, Workspace } from "../shell/workspace.svelte";
import type { ToolId, ToolLayout } from "../tools/layout.svelte";
import type { RowNoun } from "../view/menus";
import { msg } from "../i18n/i18n.svelte";

/** A window with views and the tab an action acts on: the active one, the clicked one, the one of the focus mode. */
export interface TabContext {
  ws: Workspace;
  on: Tab | undefined;
}

/** Rows of axioms a move would take, as one place sees them. */
export interface Moving {
  /** How many rows; 0 without a selection or row. */
  count: number;
  /** What they are. */
  noun: RowNoun;
  /** Whether the place offers a move at all (a row of an axiom of an editable document does); by default it does. */
  shown?: boolean;
  /** Why the rows cannot move, where they cannot. */
  blocked?: Message;
  /** Moves the rows the place has when it runs. */
  run(): void;
}

/** Rows of axioms to move to another ontology. */
export interface MoveContext {
  moving: Moving;
}

/** The project window's own: its tool windows, its project and its dialogs. */
export interface ProjectWindow {
  layout: ToolLayout;
  opening: Opening;
  recent: RecentProject[];
  /** The recent project this window shows. */
  current: string | null;
  /** Shows, focuses or hides tool window `id` (Alt+n). */
  toggleTool(id: ToolId): void;
  /** Opens a dialog of the window. */
  show(dialog: "about" | "bench" | "shortcuts"): void;
}

/** How a window opens a project folder or an ontology file: the project and the welcome window ask with the native
 *  dialog; `null` in editor and tool windows. */
export interface OpenContext {
  open: (() => void) | null;
}

/** A window with views: its keys and its main menu. */
export interface AppContext extends TabContext, MoveContext, OpenContext {
  /** The project window's own; `null` in editor and tool windows. */
  projectWindow: ProjectWindow | null;
}

/** A place that Find… and the quick fixes act on while it has the focus (or had it before a menu opened): a tool
 *  window that filters, a view whose row has problems. */
export interface Place {
  /** Opens the filter field. */
  find?: () => void;
  /** The problems where the focus is: whether there are any (else why not), showing them with their fixes, applying
   *  the first fix. */
  quickFixes?: { enabled(): true | Message; show(): void; applyFirst(): void };
}

/** Why an action on the item in focus (its quick fixes) does nothing. */
export const NOTHING_IN_FOCUS = msg("why-nothing-in-focus");

/** Whether the project keeps settings (suppressions, rules, its name): a folder does, a single file does not. */
export function hasProjectSettings(ws: Workspace): boolean {
  return ws.project?.has_settings ?? false;
}

/** Why an action that needs a project does nothing. */
export const NO_PROJECT = msg("why-no-project");

/** `true` with a project, else why not. */
export function hasProject(c: { ws: Workspace }): true | Message {
  return c.ws.project !== null ? true : NO_PROJECT;
}
