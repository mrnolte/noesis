// Tool windows in windows of their own (mode „Window“). The project window owns the layout:
// it opens and closes the windows as the layout says and applies the changes their ⋮ menus send. A tool window in
// its own window has a layout that only forwards those changes.

import type { Goal, ToolChange, ToolGoal, ToolTarget } from "../api/bindings";
import { toolTargetOf } from "../shell/transfer";
import type { Tab } from "../shell/workspace.svelte";
import { MODES, SLOTS, ToolLayout, TOOLS, type Mode, type Slot, type ToolId } from "./layout.svelte";

/** What the tab `tab` shows, for the tool windows in windows of their own. */
export function targetOfTab(tab: Tab | undefined): ToolTarget | null {
  return tab ? toolTargetOf(tab.target, tab.title, tab.kind) : null;
}

function isMode(text: string): text is Mode {
  return MODES.some(([mode]) => mode === text);
}

function isSlot(text: string): text is Slot {
  return SLOTS.some(([slot]) => slot === text);
}

export function isTool(text: string): text is ToolId {
  return TOOLS.some((t) => t.id === text);
}

/** Applies a change from the ⋮ menu (or ×: docks) of the window of tool window `id` to the project window's layout. */
export function applyChange(layout: ToolLayout, id: string, change: ToolChange) {
  if (!isTool(id)) return;
  if (change.type === "Hide") layout.hide(id);
  else if (change.type === "Dock") layout.setMode(id, "pinned");
  else if (change.type === "Mode" && isMode(change.mode)) layout.setMode(id, change.mode);
  else if (change.type === "Slot" && isSlot(change.slot)) layout.moveTo(id, change.slot);
}

/** The windows to open and to close so that exactly the tool windows in mode „Window“ have one. */
export function windowsToSync(layout: ToolLayout, open: Set<ToolId>): { opening: ToolId[]; closing: ToolId[] } {
  const wanted = new Set(layout.windowed());
  return {
    opening: [...wanted].filter((id) => !open.has(id)),
    closing: [...open].filter((id) => !wanted.has(id)),
  };
}

/** How the project window opens, closes and reports the windows of its tool windows. */
export interface ToolWindowHost {
  /** Opens the window of `id` or brings it to the front; fails if it does not start. */
  open(id: ToolId): Promise<unknown>;
  /** Closes the window of `id`, also one that still starts. */
  close(id: ToolId): Promise<unknown>;
  /** The window of `id` did not start: the tool window is docked again. */
  failed(id: ToolId, error: unknown): void;
}

/** The windows of the tool windows in mode „Window“: they follow the layout, and the layout follows a window that
 *  does not start. */
export class ToolWindows {
  private readonly layout: ToolLayout;
  private readonly host: ToolWindowHost;
  /** The tool windows that have a window or get one, each with the attempt that opens it: the answer to an earlier
   *  attempt, in this project or one before, changes nothing. */
  private readonly open = new Map<ToolId, number>();
  private attempts = 0;
  /** The last closing of each window: the next one of the same tool window opens after it. */
  private readonly closing = new Map<ToolId, Promise<void>>();
  private root: string | null = null;

  constructor(layout: ToolLayout, host: ToolWindowHost) {
    this.layout = layout;
    this.host = host;
  }

  /** Exactly the tool windows in mode „Window“ have one; another project (`root`) starts them anew. */
  sync(root: string | null) {
    if (root !== this.root) {
      for (const id of [...this.open.keys()]) this.close(id);
      this.root = root;
    }
    if (root === null) return;
    const { opening, closing } = windowsToSync(this.layout, new Set(this.open.keys()));
    for (const id of closing) this.close(id);
    for (const id of opening) {
      this.open.set(id, ++this.attempts);
      void this.show(id);
    }
  }

  /** Shows the window of `id` in front, as part of the attempt that opens it now. */
  async show(id: ToolId) {
    const attempt = this.open.get(id);
    if (attempt === undefined) return;
    await this.closing.get(id);
    if (this.open.get(id) !== attempt) return;
    try {
      await this.host.open(id);
    } catch (error) {
      // Hidden, docked or opened anew meanwhile: nothing is missing.
      if (this.open.get(id) !== attempt) return;
      this.open.delete(id);
      applyChange(this.layout, id, { type: "Dock" });
      this.host.failed(id, error);
      return;
    }
    // The app may have taken the closing before this opening.
    if (!this.open.has(id)) this.close(id);
  }

  /** The window of `id` closed by itself (×). */
  gone(id: string) {
    if (isTool(id)) this.open.delete(id);
  }

  private close(id: ToolId) {
    this.open.delete(id);
    const closed = (this.closing.get(id) ?? Promise.resolve())
      .then(() => this.host.close(id))
      .then(
        () => {},
        () => {},
      );
    this.closing.set(id, closed);
  }
}

/** The tool window whose list has `goal`. */
export function toolOf(goal: Goal): ToolId {
  if (goal.type === "Problems" || goal.type === "Counted") return "problems";
  return goal.type === "Entity" ? "entities" : "project";
}

/** What the lists of a window select next, each until it takes it and only while the window shows the project it is
 *  of: a list that still loads, or whose project is not there yet, takes it later. */
export class ListGoals {
  private entity: ToolGoal | null = $state.raw(null);
  private file: ToolGoal | null = $state.raw(null);
  private readonly root: () => string | null;

  constructor(root: () => string | null) {
    this.root = root;
  }

  ask(goal: ToolGoal) {
    if (goal.goal.type === "Entity") this.entity = goal;
    else this.file = goal;
  }

  /** The entity the Entities tool window selects. */
  readonly locateEntity: { iri: string } | null = $derived.by(() => {
    const goal = this.entity?.project === this.root() ? this.entity?.goal : undefined;
    return goal?.type === "Entity" ? { iri: goal.iri } : null;
  });

  /** The document or file the Project tool window selects. */
  readonly locate: { doc: number } | { path: string } | null = $derived.by(() => {
    const goal = this.file?.project === this.root() ? this.file?.goal : undefined;
    if (goal?.type === "Document") return { doc: goal.doc };
    return goal?.type === "File" ? { path: goal.path } : null;
  });

  entityTaken() {
    this.entity = null;
  }

  fileTaken() {
    this.file = null;
  }

  clear() {
    this.entity = null;
    this.file = null;
  }
}

/** The layout of a tool window in its own window: its menu shows the state, every change goes to the project
 *  window. Losing the focus changes nothing (the mode is „Window“). */
export class RemoteLayout extends ToolLayout {
  private send: (change: ToolChange) => void;

  constructor(id: ToolId, slot: Slot, send: (change: ToolChange) => void) {
    super();
    this.send = send;
    this.tools = { ...this.tools, [id]: { slot, mode: "window", visible: true } };
  }

  override hide() {
    this.send({ type: "Hide" });
  }

  override setMode(_id: ToolId, mode: Mode) {
    if (mode !== "window") this.send({ type: "Mode", mode });
  }

  override moveTo(_id: ToolId, slot: Slot) {
    this.send({ type: "Slot", slot });
  }

  override focusLeft() {}

  /** A slot name from the core, checked. */
  static slot(text: string): Slot {
    return isSlot(text) ? text : "lt";
  }
}
