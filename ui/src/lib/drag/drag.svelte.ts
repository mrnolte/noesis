// Pointer drags share a ghost and target preview across tabs, tool windows and rows. Target finding is supplied
// by the caller so geometry rules can be tested independently of pointer events.

/** A rectangle in px, in window coordinates. */
export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** Where a drag would land: what to do, how to say it and the area the item takes there. */
export interface DropTarget<T> {
  value: T;
  /** E.g. „Left Top“, „Split Right“, „Float“, „Open in New Window“. */
  label: string;
  /** The area the item takes after the drop; none outside the window. */
  preview: Rect | null;
}

/** What is dragged, as the picture at the pointer shows it. */
interface DragItem {
  title: string;
  /** An SVG icon (trusted markup from `icons`), or a kind badge letter. */
  icon: string;
  /** The kind badge class for a tab (`kb-Class`), if the icon is a letter. */
  badge?: string;
}

/** A pointer position: in the window and on the screen (for a new window there). */
export interface Point {
  x: number;
  y: number;
  screenX: number;
  screenY: number;
  /** Ctrl, Alt or Cmd is held: hierarchy drops add instead of moving. */
  copy?: boolean;
}

/** The px a pointer moves before a press becomes a drag. */
export const THRESHOLD = 4;

/** The drag under way in this page, for the picture and the preview (`DragLayer`). */
export class DragState {
  item: DragItem | null = $state(null);
  x = $state(0);
  y = $state(0);
  target: DropTarget<unknown> | null = $state(null);

  get active(): boolean {
    return this.item !== null;
  }
}

export const dragging = new DragState();

/** Whether `point` is outside the window's content. */
export function outside(point: { x: number; y: number }, width = window.innerWidth, height = window.innerHeight): boolean {
  return point.x < 0 || point.y < 0 || point.x >= width || point.y >= height;
}

/** Whether `event` comes with the main button no longer held: the release of a press was missed (it can be, e.g. when
 *  it happened outside the window), and the press is over. */
export function released(event: PointerEvent): boolean {
  return (event.buttons & 1) === 0;
}

/** Ends the press being heard, by a grip or a drag: one at a time. */
let following: (() => void) | null = null;

/** The events that end a press; after the first, the others find no listener. */
const ENDS = ["pointerup", "pointercancel", "lostpointercapture"] as const;

/**
 * Hears the pointer of the press `event` on the window, where its events come also when `element` is gone: `move`
 * with every move of that pointer, `ended` once with its release, or with `null` when it ends otherwise (a cancel, a
 * move without the main button held, a new press heard, `stop`). A press bound to its `element` ends also with the loss
 * of the capture and once `element` left the page; with `null` it outlives its source (a dragged row the list
 * unmounts while scrolling). Other pointers are no part of it. Returns `stop`.
 */
function track(
  event: PointerEvent,
  element: HTMLElement | null,
  move: (e: PointerEvent) => void,
  ended: (release: PointerEvent | null) => void,
): () => void {
  following?.();
  const id = event.pointerId;
  let done = false;
  const finish = (release: PointerEvent | null) => {
    if (done) return;
    done = true;
    window.removeEventListener("pointermove", moved, true);
    for (const type of ENDS) window.removeEventListener(type, end, true);
    if (following === stop) following = null;
    ended(release);
  };
  const gone = () => element !== null && !element.isConnected;
  const moved = (e: PointerEvent) => {
    if (e.pointerId !== id) return;
    if (released(e) || gone()) finish(null);
    else move(e);
  };
  const end = (e: PointerEvent) => {
    if (e.pointerId !== id || (element === null && e.type === "lostpointercapture")) return;
    finish(e.type === "pointerup" && !gone() ? e : null);
  };
  const stop = () => finish(null);
  following = stop;
  window.addEventListener("pointermove", moved, true);
  for (const type of ENDS) window.addEventListener(type, end, true);
  return stop;
}

/**
 * Follows the press `event` on its element (a divider, a grip, a thumb) until it ends: `move` with every move of
 * that pointer, `end` once when the press ends in any way (see `track`). The element captures the pointer, so the
 * moves keep coming outside it.
 */
export function followPress(event: PointerEvent, move: (e: PointerEvent) => void, end: () => void = () => {}): void {
  const element = event.currentTarget as HTMLElement;
  try {
    element.setPointerCapture?.(event.pointerId);
  } catch {
    // Not every element can capture (e.g. in tests).
  }
  track(event, element, move, () => end());
}

/**
 * Starts watching a press for a drag (`pointerdown` of the source). Once the pointer moves `THRESHOLD` px, `item`
 * follows it and `find` says the target under it; releasing asks `find` at the release, with the keys held then, and
 * calls `drop` with that target, Esc cancels. The click after a drag is swallowed; a press without a drag stays a
 * click. `ended` hears the end and whether it was dropped on a target: not after Esc, nor released where there is
 * none, nor when the press ended otherwise (see `track`), so the caller can restore the source. Returns what ends the
 * press like Esc.
 */
export function startDrag<T>(
  event: PointerEvent,
  item: DragItem,
  find: (point: Point) => DropTarget<T> | null,
  drop: (target: DropTarget<T>, point: Point) => void,
  state: DragState = dragging,
  ended?: (dropped: boolean) => void,
): () => void {
  if (event.button !== 0) return () => {};
  const source = event.currentTarget as HTMLElement | null;
  const start = { x: event.clientX, y: event.clientY };
  let active = false;
  // The last point asked and its answer: a release there takes it, without asking `find` (and its effects) again.
  let last: { point: Point; target: DropTarget<T> | null } | null = null;
  // Pointer capture keeps the moves coming when the pointer leaves the element, and in WebView2 the window. Only
  // once the drag starts: with capture the click of a plain press goes to the source, not to the button in it.
  const capture = () => {
    try {
      source?.setPointerCapture?.(event.pointerId);
    } catch {
      // Not every element can capture (e.g. in tests); moves over the window still come.
    }
  };
  const point = (e: PointerEvent): Point => ({
    x: e.clientX,
    y: e.clientY,
    screenX: e.screenX,
    screenY: e.screenY,
    copy: e.ctrlKey || e.altKey || e.metaKey,
  });
  const move = (e: PointerEvent) => {
    if (!active) {
      if (Math.hypot(e.clientX - start.x, e.clientY - start.y) < THRESHOLD) return;
      active = true;
      capture();
      state.item = item;
    }
    e.preventDefault();
    const p = point(e);
    const target = find(p);
    last = { point: p, target };
    state.x = p.x;
    state.y = p.y;
    state.target = target;
  };
  const same = (a: Point, b: Point) => a.x === b.x && a.y === b.y && a.copy === b.copy;
  const finished = (release: PointerEvent | null) => {
    window.removeEventListener("keydown", key, true);
    state.item = null;
    state.target = null;
    if (active) swallowClick();
    const at = release && active ? point(release) : null;
    let target: DropTarget<T> | null = null;
    try {
      if (at) target = last && same(last.point, at) ? last.target : find(at);
    } finally {
      ended?.(target !== null);
    }
    if (target && at) drop(target, at);
  };
  const stop = track(event, null, move, finished);
  const key = (e: KeyboardEvent) => {
    if (e.key !== "Escape" || !active) return;
    e.preventDefault();
    e.stopPropagation();
    stop();
  };
  window.addEventListener("keydown", key, true);
  return stop;
}

/** The click that follows the release of a drag does nothing. */
function swallowClick() {
  const stop = (e: MouseEvent) => {
    e.preventDefault();
    e.stopPropagation();
  };
  window.addEventListener("click", stop, { capture: true, once: true });
  setTimeout(() => window.removeEventListener("click", stop, true), 0);
}
