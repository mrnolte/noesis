// Tool windows in windows of their own (mode „Window“). The project window owns the layout:
// it opens and closes the windows as the layout says and applies the changes their ⋮ menus send. A tool window in
// its own window has a layout that only forwards those changes.

import type { ToolChange, ToolTarget } from "../api/bindings";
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
