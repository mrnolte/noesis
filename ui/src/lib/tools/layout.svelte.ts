// Tool visibility, slot order and geometry. Components render this state; persistence stores it.

import { tick } from "svelte";
import type { EntityKindDto, Message } from "../api/bindings";
import { keyText } from "../actions/action";
import { app } from "../actions/platform.svelte";
import { pluralOf } from "../kinds";
import { msg, worded } from "../i18n/i18n.svelte";

/** Tool IDs shared by layout, persistence, stripes and native tool windows. */
export type ToolId =
  | "entities"
  | "project"
  | "notifications"
  | "problems"
  | "language"
  | "classes"
  | "objectProperties"
  | "dataProperties"
  | "annotationProperties"
  | "individuals"
  | "datatypes";

/** Left top/bottom, right top/bottom, bottom left/right. */
export type Slot = "lt" | "lb" | "rt" | "rb" | "bl" | "br";

/** Docked pinned, docked unpinned, undocked, float, own window. */
export type Mode = "pinned" | "unpinned" | "undock" | "float" | "window";

interface ToolState {
  slot: Slot;
  mode: Mode;
  visible: boolean;
}

/** A floating tool window inside the project window: position and size in px. */
export interface Box {
  x: number;
  y: number;
  w: number;
  h: number;
}

interface ToolInfo {
  id: ToolId;
  title: Message;
  /** Alt+1, Alt+2; `null` for those without. */
  shortcut: string | null;
  /** For the tool windows of one entity kind: the kind. */
  kind?: EntityKindDto;
}

export const TOOLS: ToolInfo[] = [
  { id: "entities", title: msg("tool-entities"), shortcut: "Alt+1" },
  { id: "classes", title: pluralOf("Class"), shortcut: null, kind: "Class" },
  { id: "objectProperties", title: pluralOf("ObjectProperty"), shortcut: null, kind: "ObjectProperty" },
  { id: "dataProperties", title: pluralOf("DataProperty"), shortcut: null, kind: "DataProperty" },
  { id: "annotationProperties", title: pluralOf("AnnotationProperty"), shortcut: null, kind: "AnnotationProperty" },
  { id: "individuals", title: pluralOf("NamedIndividual"), shortcut: null, kind: "NamedIndividual" },
  { id: "datatypes", title: pluralOf("Datatype"), shortcut: null, kind: "Datatype" },
  { id: "project", title: msg("tool-project"), shortcut: "Alt+2" },
  { id: "notifications", title: msg("tool-notifications"), shortcut: null },
  { id: "problems", title: msg("menu-problems"), shortcut: "Alt+6" },
  { id: "language", title: msg("language-window"), shortcut: null },
];

/** The title of a tool window with its shortcut, for tooltips. */
function toolTitle(tool: ToolInfo): string {
  return tool.shortcut ? `${worded(tool.title)} (${keyText(tool.shortcut, app.info.platform)})` : worded(tool.title);
}

export const SLOTS: [Slot, Message][] = [
  ["lt", msg("slot-left-top")],
  ["lb", msg("slot-left-bottom")],
  ["rt", msg("slot-right-top")],
  ["rb", msg("slot-right-bottom")],
  ["bl", msg("slot-bottom-left")],
  ["br", msg("slot-bottom-right")],
];

export const MODES: [Mode, Message][] = [
  ["pinned", msg("mode-pinned")],
  ["unpinned", msg("mode-unpinned")],
  ["undock", msg("mode-undock")],
  ["float", msg("mode-float")],
  ["window", msg("mode-window")],
];

/** The sizes of the docked areas (260 px left, 280 px right, 190 px bottom) and the share of the top part. */
export interface Sizes {
  left: number;
  right: number;
  bottom: number;
  /** The share of the top slot of each side and of the left slot at the bottom, 0..1. */
  leftSplit: number;
  rightSplit: number;
  bottomSplit: number;
}

export const DEFAULT_SIZES: Sizes = { left: 260, right: 280, bottom: 190, leftSplit: 0.5, rightSplit: 0.5, bottomSplit: 0.5 };

/** The smallest sizes a docked area takes by dragging. */
export const MIN_SIDE = 160;
const MIN_BOTTOM = 100;
const MIN_SPLIT = 0.15;

/** Whether `which` is a share of an area, not a size in px. */
export const isShare = (which: keyof Sizes) => which.endsWith("Split");

/** The sizes a divider sets `which` to: px for an area, a share for a split. */
export function limits(which: keyof Sizes): { min: number; max: number } {
  if (isShare(which)) return { min: MIN_SPLIT, max: 1 - MIN_SPLIT };
  return { min: which === "bottom" ? MIN_BOTTOM : MIN_SIDE, max: Number.POSITIVE_INFINITY };
}

/** Whether `value`, read from a file, is a size `which` can have. */
function inLimits(which: keyof Sizes, value: unknown): value is number {
  const { min, max } = limits(which);
  return typeof value === "number" && Number.isFinite(value) && value >= min && value <= max;
}

/** The gap between the areas, which is also the divider. */
export const GAP = 6;
/** What the areas leave to the editor in the middle. */
const MIN_EDITOR = { width: 200, height: 120 };

/** The areas at the left and right and at the bottom, in px. */
export type Area = "left" | "right" | "bottom";

/** The work area as laid out, `null` before it is measured. */
type Room = { width: number; height: number } | null;
/** Which sides show tool windows. */
type Beside = { left: boolean; right: boolean };

/** The size a side showed in a work area `room` px wide when the other one was changed: what that one gives up goes to
 *  the editor. */
export interface Held {
  side: "left" | "right";
  size: number;
  room: number;
}

/** The area `slot` is in. */
function areaOf(slot: Slot): Area {
  return slot[0] === "l" ? "left" : slot[0] === "r" ? "right" : "bottom";
}

/** The share between the two places of an area. */
const splitOf = (area: Area) => `${area}Split` as const;

/** What a tool window in `slot` shares its room with: those at both sides, or those at the bottom. */
const rowOf = (slot: Slot) => (areaOf(slot) === "bottom" ? "bottom" : "sides");

/** What sets how large a docked tool window shows. */
interface DockedSize {
  size: number;
  split: number;
  held: Held | null;
}

/** A docked tool window as large as it gets: the sizes from before, and those it was given. */
interface Grown {
  id: ToolId;
  slot: Slot;
  area: Area;
  before: DockedSize;
  after: DockedSize;
}

const sameBox = (a: Box, b: Box) => a.x === b.x && a.y === b.y && a.w === b.w && a.h === b.h;

/** How large the areas show in a work area of the size `room`, and how large each can get there: the editor keeps its
 *  room, whatever was set in a larger window. */
export function fitted(
  sizes: Sizes,
  room: Room,
  beside: Beside,
  held: Held | null = null,
): { sizes: Sizes; max: Record<Area, number> } {
  if (!room) return { sizes, max: { left: Number.POSITIVE_INFINITY, right: Number.POSITIVE_INFINITY, bottom: Number.POSITIVE_INFINITY } };
  const wide = (other: number) => Math.max(MIN_SIDE, room.width - MIN_EDITOR.width - GAP - (other > 0 ? other + GAP : 0));
  // A window that grows gives the side that is held what it grows by.
  const most = (side: "left" | "right") =>
    held?.side === side && beside.left && beside.right ? held.size + Math.max(0, room.width - held.room) : Number.POSITIVE_INFINITY;
  const left = Math.min(sizes.left, most("left"), wide(beside.right ? MIN_SIDE : 0));
  const right = Math.min(sizes.right, most("right"), wide(beside.left ? left : 0));
  const max = {
    left: wide(beside.right ? right : 0),
    right: wide(beside.left ? left : 0),
    bottom: Math.max(MIN_BOTTOM, room.height - MIN_EDITOR.height - GAP),
  };
  return { sizes: { ...sizes, left, right, bottom: Math.min(sizes.bottom, max.bottom) }, max };
}

/** Whether `box` has a place and a size: a floating tool window shows there. */
function placed(box: { x?: number; y?: number; w?: number; h?: number }): box is Box {
  const finite = (n: unknown): n is number => typeof n === "number" && Number.isFinite(n);
  return finite(box.x) && finite(box.y) && finite(box.w) && finite(box.h) && box.w > 0 && box.h > 0;
}

/** Default slots, modes and visibility. Kind-specific tools start hidden. */
function defaultTools(): Record<ToolId, ToolState> {
  const hidden = (): ToolState => ({ slot: "lt", mode: "pinned", visible: false });
  return {
    entities: { slot: "lt", mode: "pinned", visible: true },
    classes: hidden(),
    objectProperties: hidden(),
    dataProperties: hidden(),
    annotationProperties: hidden(),
    individuals: hidden(),
    datatypes: hidden(),
    project: { slot: "lb", mode: "pinned", visible: true },
    notifications: { slot: "rb", mode: "pinned", visible: false },
    // Problems bottom left, shown at the first start.
    problems: { slot: "bl", mode: "pinned", visible: true },
    // Language bottom right, hidden: the metrics of an ontology open it.
    language: { slot: "br", mode: "pinned", visible: false },
  };
}

/** The order of the buttons on the stripes by default. */
function defaultOrder(): ToolId[] {
  return TOOLS.map((t) => t.id);
}

/** An entry of a stripe: a tool window button, the line between the top and bottom group, the space before Bottom. */
export type StripeEntry = { kind: "button"; id: ToolId; slot: Slot; title: string; on: boolean } | { kind: "separator" } | { kind: "space" };

/** Takes part in the docked layout: shown in a slot, taking room. */
function takesRoom(state: ToolState): boolean {
  return state.visible && (state.mode === "pinned" || state.mode === "unpinned");
}

/** Shows in its slot's place: docked or undocked over the editor. */
function inSlot(state: ToolState): boolean {
  return state.visible && (state.mode === "pinned" || state.mode === "unpinned" || state.mode === "undock");
}

export class ToolLayout {
  tools: Record<ToolId, ToolState> = $state(defaultTools());
  sizes: Sizes = $state({ ...DEFAULT_SIZES });
  /** The side that stays as it shows. */
  held: Held | null = $state.raw(null);
  floats: Partial<Record<ToolId, Box>> = $state({});
  /** Where a tool window dragged out of the project window gets its own window, on the screen. */
  windowAt: Partial<Record<ToolId, { x: number; y: number }>> = $state({});
  /** The tool windows „Maximize Editor“ hid, to show again; `null` if it did not. */
  restoring: ToolId[] | null = $state(null);
  /** What takes the focus in each tool window that shows (its tree, its list), as the window names it. */
  readonly focusTargets = new Map<ToolId, () => HTMLElement | null | undefined>();
  /** The order of the buttons on the stripes: within a slot they follow it. */
  order: ToolId[] = $state(defaultOrder());

  /** The tool window in `slot` that takes room there, if any. */
  docked(slot: Slot): ToolId | null {
    return this.ids().find((id) => this.tools[id].slot === slot && takesRoom(this.tools[id])) ?? null;
  }

  /** The tool window undocked over the editor at `slot`, if any. */
  undocked(slot: Slot): ToolId | null {
    return this.ids().find((id) => this.tools[id].slot === slot && this.tools[id].visible && this.tools[id].mode === "undock") ?? null;
  }

  /** The floating tool windows that show. */
  floating(): ToolId[] {
    return this.ids().filter((id) => this.tools[id].visible && this.tools[id].mode === "float");
  }

  /** The tool windows that show in windows of their own. */
  windowed(): ToolId[] {
    return this.ids().filter((id) => this.tools[id].visible && this.tools[id].mode === "window");
  }

  /** Shows `id`; another one in its slot goes (one per slot). */
  show(id: ToolId) {
    const state = this.tools[id];
    const next = { ...this.tools, [id]: { ...state, visible: true } };
    if (inSlot(next[id])) {
      for (const other of this.ids()) {
        if (other !== id && next[other].slot === state.slot && inSlot(next[other])) next[other] = { ...next[other], visible: false };
      }
    }
    this.tools = next;
  }

  /** Gives the tool window `id` the focus: what it names (its tree, its list), or the window itself. Without
   *  scrolling: the window clips, and a focus that scrolls would move its content under its head. */
  focus(id: ToolId) {
    const target = this.focusTargets.get(id)?.() ?? document.querySelector<HTMLElement>(`[data-tool="${id}"]`);
    target?.focus({ preventScroll: true });
  }

  /** Shows `id` with the focus in it, so that its keys work at once. */
  async open(id: ToolId) {
    this.show(id);
    await tick();
    this.focus(id);
  }

  hide(id: ToolId) {
    this.tools = { ...this.tools, [id]: { ...this.tools[id], visible: false } };
  }

  /** The stripe button and Alt+n: shows a hidden tool window, hides a shown one. */
  toggle(id: ToolId) {
    if (this.tools[id].visible) this.hide(id);
    else this.show(id);
  }

  /** Puts the button of `id` right before the one of `before` on its stripe, or at the end of its slot (`null`). */
  place(id: ToolId, before: ToolId | null) {
    if (before === id) return;
    const rest = this.order.filter((t) => t !== id);
    const at = before === null ? -1 : rest.indexOf(before);
    if (at >= 0) {
      rest.splice(at, 0, id);
    } else {
      // At the end of its slot: after the last one there, else at the end.
      const slot = this.tools[id].slot;
      let last = -1;
      rest.forEach((t, i) => {
        if (this.tools[t].slot === slot) last = i;
      });
      rest.splice(last + 1, 0, id);
    }
    this.order = rest;
  }

  /** The tool windows in `slot`, in the order of the stripe. */
  inSlot(slot: Slot): ToolId[] {
    return this.order.filter((id) => this.tools[id].slot === slot);
  }

  /** „Move To“: into `slot`, docked pinned if it floated, undocked or had a window of its own; shown. */
  moveTo(id: ToolId, slot: Slot) {
    const state = this.tools[id];
    const mode: Mode = state.mode === "unpinned" ? "unpinned" : "pinned";
    this.tools = { ...this.tools, [id]: { slot, mode, visible: state.visible } };
    this.show(id);
  }

  /** „View Mode“: shown in `mode`. */
  setMode(id: ToolId, mode: Mode) {
    const state = this.tools[id];
    this.tools = { ...this.tools, [id]: { ...state, mode } };
    if (mode === "float" && !this.floats[id]) this.floats = { ...this.floats, [id]: { x: 60, y: 40, w: 340, h: 440 } };
    this.show(id);
  }

  /** The focus left `id`: unpinned and undocked tool windows go (IntelliJ). */
  focusLeft(id: ToolId) {
    const mode = this.tools[id].mode;
    if (this.tools[id].visible && (mode === "unpinned" || mode === "undock")) this.hide(id);
  }

  /** Whether „Maximize Editor“ hid all tool windows and none shows since. */
  get maximized(): boolean {
    return this.restoring !== null && this.ids().every((id) => !this.tools[id].visible);
  }

  /** Maximize Editor (Ctrl+Shift+F12, double click on a tab): hides all tool windows and remembers which showed;
   *  again, with none shown, they show again (Restore Layout). */
  toggleMaximized() {
    const shown = this.ids().filter((id) => this.tools[id].visible);
    if (shown.length > 0) {
      this.restoring = shown;
      this.hideAll();
    } else if (this.restoring !== null) {
      for (const id of this.restoring) this.show(id);
      this.restoring = null;
    }
  }

  /** Window ▸ Hide All Tool Windows. */
  hideAll() {
    const next = { ...this.tools };
    for (const id of this.ids()) next[id] = { ...next[id], visible: false };
    this.tools = next;
  }

  /** The tool window's own window opens at `at` on the screen (dragged out of the project window). */
  placeWindow(id: ToolId, at: { x: number; y: number }) {
    this.windowAt = { ...this.windowAt, [id]: at };
  }

  /** The size of the work area, as laid out; `null` before it is measured, and in a window without one. */
  room = $state.raw<Room>(null);

  /** Which sides show tool windows. */
  get beside(): Beside {
    const any = (...slots: Slot[]) => slots.some((slot) => this.docked(slot) !== null);
    return { left: any("lt", "lb"), right: any("rt", "rb") };
  }

  /** The tool window grown at the sides, which share their room, and the one at the bottom. */
  private grownSizes = $state.raw<Partial<Record<"sides" | "bottom", Grown>>>({});
  /** The floating tool windows grown: where they were, and where they are since. */
  private grownBoxes = $state.raw<Partial<Record<ToolId, { before: Box; after: Box }>>>({});

  /** Whether `toggleSize` can do something for `id`: its own window has the buttons of the system. */
  sizable(id: ToolId): boolean {
    const { mode } = this.tools[id];
    return this.room !== null && mode !== "window" && (mode !== "float" || this.floats[id] !== undefined);
  }

  /** Whether `toggleSize` made `id` as large as it gets, and nothing changed its size since. */
  grown(id: ToolId): boolean {
    const { mode, slot } = this.tools[id];
    if (mode === "float") {
      const [grown, box] = [this.grownBoxes[id], this.floats[id]];
      return grown !== undefined && box !== undefined && sameBox(grown.after, box);
    }
    const grown = this.grownSizes[rowOf(slot)];
    return mode !== "window" && grown?.id === id && grown.slot === slot && this.stays(grown);
  }

  /** Whether the sizes are still those `grown` was given. */
  private stays({ area, after }: Grown): boolean {
    return this.sizes[area] === after.size && this.sizes[splitOf(area)] === after.split;
  }

  /** Makes `id` as large as the dividers allow, or gives it back the size from before. A size the user set meanwhile is
   *  the one it goes back to next time. */
  toggleSize(id: ToolId) {
    if (!this.sizable(id)) return;
    const back = this.grown(id);
    const { slot, mode } = this.tools[id];
    if (mode === "float") return this.toggleBox(id, back);
    const row = rowOf(slot);
    const other = this.grownSizes[row];
    // One that shares its room gives it back first.
    if (other && this.stays(other)) this.giveBack(other);
    this.grownSizes = { ...this.grownSizes, [row]: undefined };
    if (back) return;
    const area = areaOf(slot);
    const split = splitOf(area);
    const before = { size: this.sizes[area], split: this.sizes[split], held: this.held };
    const at = { room: this.room, beside: this.beside };
    this.hold(area, at);
    const size = fitted(this.sizes, at.room, at.beside, this.held).max[area];
    const share = slot[1] === "t" || slot === "bl" ? 1 - MIN_SPLIT : MIN_SPLIT;
    this.sizes = { ...this.sizes, [area]: size, [split]: share };
    this.grownSizes = { ...this.grownSizes, [row]: { id, slot, area, before, after: { size, split: share, held: this.held } } };
  }

  private giveBack({ area, before, after }: Grown) {
    this.sizes = { ...this.sizes, [area]: before.size, [splitOf(area)]: before.split };
    // Unless a divider holds a side since.
    if (this.held === after.held) this.held = before.held;
  }

  private toggleBox(id: ToolId, back: boolean) {
    const [box, room, grown] = [this.floats[id], this.room, this.grownBoxes[id]];
    if (!box || !room) return;
    const after = { x: 0, y: 0, w: room.width, h: room.height };
    this.grownBoxes = { ...this.grownBoxes, [id]: back ? undefined : { before: { ...box }, after } };
    this.setFloat(id, back && grown ? grown.before : after);
  }

  setFloat(id: ToolId, box: Box) {
    this.floats = { ...this.floats, [id]: box };
  }

  /** Sets a size by a divider, within its limits and, with `at`, what there is for it there (`fitted`): then the other
   *  side stays as it shows, and a size that is all there is for it stays what it was set to. */
  resize(which: keyof Sizes, value: number, at: { room: Room; beside: Beside } | null = null) {
    const { min, max } = limits(which);
    let next = Math.min(max, Math.max(min, value));
    if (at !== null && (which === "left" || which === "right" || which === "bottom")) {
      const fit = fitted(this.sizes, at.room, at.beside, this.held);
      next = Math.min(next, fit.max[which]);
      if (next === fit.sizes[which]) return;
      this.hold(which, at);
    }
    this.sizes = { ...this.sizes, [which]: next };
  }

  /** The side beside `which`, which is about to change, stays as it shows. */
  private hold(which: keyof Sizes, at: { room: Room; beside: Beside }) {
    if (at.room === null || (which !== "left" && which !== "right")) return;
    const side = which === "left" ? "right" : "left";
    this.held = { side, size: fitted(this.sizes, at.room, at.beside, this.held).sizes[side], room: at.room.width };
  }

  /** View ▸ Restore Default Layout: the tool windows back in their slots, modes, sizes and visibility of
   *  the default; floating ones and own windows dock. */
  restoreDefault() {
    this.grownSizes = {};
    this.grownBoxes = {};
    this.tools = defaultTools();
    this.order = defaultOrder();
    this.sizes = { ...DEFAULT_SIZES };
    this.held = null;
    this.floats = {};
    this.windowAt = {};
    this.restoring = null;
  }

  /** The layout as it is, to keep. */
  snapshot(): {
    tools: Record<string, ToolState>;
    sizes: Record<string, number>;
    floats: Record<string, Box>;
    windowAt: Record<string, { x: number; y: number }>;
    restoring: ToolId[] | null;
    order: ToolId[];
    held: Held | null;
  } {
    return {
      tools: { ...this.tools },
      sizes: { ...this.sizes },
      floats: { ...this.floats },
      windowAt: { ...this.windowAt },
      restoring: this.restoring ? [...this.restoring] : null,
      order: [...this.order],
      held: this.held && { ...this.held },
    };
  }

  /** Takes over a kept layout: what does not fit (an unknown tool window, slot or mode, a size a divider could not
   *  set, a floating box without a size) stays as by default. */
  restore(kept: {
    tools?: Record<string, { slot: string; mode: string; visible?: boolean }>;
    sizes?: Record<string, number>;
    floats?: Record<string, { x?: number; y?: number; w?: number; h?: number }>;
    windowAt?: Record<string, { x?: number; y?: number }>;
    restoring?: string[] | null;
    order?: string[];
    held?: { side?: string; size?: number | null; room?: number | null } | null;
  }) {
    const tools = defaultTools();
    for (const id of this.ids()) {
      const saved = kept.tools?.[id];
      if (!saved) continue;
      const slot = SLOTS.find(([s]) => s === saved.slot)?.[0];
      const mode = MODES.find(([m]) => m === saved.mode)?.[0];
      if (slot && mode) tools[id] = { slot, mode, visible: saved.visible ?? false };
    }
    // One tool window per slot shows.
    for (const id of this.ids()) {
      const state = tools[id];
      if (!inSlot(state)) continue;
      for (const other of this.ids()) {
        if (other !== id && tools[other].slot === state.slot && inSlot(tools[other])) tools[other] = { ...tools[other], visible: false };
      }
    }
    this.tools = tools;
    const sizes = { ...DEFAULT_SIZES };
    for (const key of Object.keys(DEFAULT_SIZES) as (keyof Sizes)[]) {
      const value = kept.sizes?.[key];
      if (inLimits(key, value)) sizes[key] = value;
    }
    this.sizes = sizes;
    const { side, size, room } = kept.held ?? {};
    const whole = (side === "left" || side === "right") && inLimits(side, size) && typeof room === "number" && Number.isFinite(room) && room > 0;
    this.held = whole ? { side, size, room } : null;
    const floats: Partial<Record<ToolId, Box>> = {};
    const windowAt: Partial<Record<ToolId, { x: number; y: number }>> = {};
    for (const id of this.ids()) {
      const box = kept.floats?.[id];
      if (box && placed(box)) floats[id] = { x: box.x, y: box.y, w: box.w, h: box.h };
      const at = kept.windowAt?.[id];
      if (at && typeof at.x === "number" && typeof at.y === "number") windowAt[id] = { x: at.x, y: at.y };
    }
    this.floats = floats;
    this.windowAt = windowAt;
    this.restoring = kept.restoring ? kept.restoring.filter((id): id is ToolId => this.ids().includes(id as ToolId)) : null;
    // Known ones in the kept order, new ones where the default has them.
    const known = (kept.order ?? []).filter((id, i, all): id is ToolId => this.ids().includes(id as ToolId) && all.indexOf(id) === i);
    const order = [...known];
    for (const id of defaultOrder()) {
      if (order.includes(id)) continue;
      const before = defaultOrder()
        .slice(defaultOrder().indexOf(id) + 1)
        .find((next) => order.includes(next));
      order.splice(before === undefined ? order.length : order.indexOf(before), 0, id);
    }
    this.order = order;
  }

  /** Double click on a divider: back to the default size. */
  resetSize(which: keyof Sizes, at: { room: Room; beside: Beside } | null = null) {
    if (at !== null) this.hold(which, at);
    this.sizes = { ...this.sizes, [which]: DEFAULT_SIZES[which] };
  }

  /** The entries of the left or the right stripe: top group | bottom group … Bottom group. */
  stripe(side: "left" | "right"): StripeEntry[] {
    const [top, bottom, low]: Slot[] = side === "left" ? ["lt", "lb", "bl"] : ["rt", "rb", "br"];
    const group = (slot: Slot): StripeEntry[] =>
      this.inSlot(slot).map((id) => {
        const tool = TOOLS.find((t) => t.id === id) as ToolInfo;
        return { kind: "button", id, slot, title: toolTitle(tool), on: this.tools[id].visible };
      });
    const upper = group(top);
    const lower = group(bottom);
    const out: StripeEntry[] = [...upper];
    if (upper.length > 0 && lower.length > 0) out.push({ kind: "separator" });
    out.push(...lower, { kind: "space" }, ...group(low));
    return out;
  }

  private ids(): ToolId[] {
    return TOOLS.map((t) => t.id);
  }
}
