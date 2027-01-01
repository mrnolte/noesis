// Overlay scroll bars: sibling rails cover the scrolling element's edges without taking layout space
// or scrolling with its content. Tab strips use a thin horizontal bar at the top, revealed on hover.

import { followPress } from "../drag/drag.svelte";
import { offsetOf, thumbOf } from "./thumb";
import { wheelPixels } from "./wheel";

/** The breadth of a rail, in px; the thumb is thinner and widens on hover. */
const RAIL = 10;

/** The breadth of the rail of a thin bar, in px. */
const THIN_RAIL = 6;
/** How long a bar shown on hover stays after the pointer left, in ms. */
const LINGER_MS = 150;

type Axis = "y" | "x";

/** A problem's position in the content, from 0 to 1, drawn on the vertical rail. */
export interface RailMark {
  at: number;
  /** `Error`, `Warning` or `WeakWarning`: the color. */
  severity: string;
  /** What `onmark` gets. */
  key: string;
}

/** Where and when the bars show. */
export interface OverlayOptions {
  /** Strokes along the vertical rail in each problem's severity color. */
  marks?: RailMark[];
  /** A click on a mark. */
  onmark?: (key: string, stroke: HTMLElement) => void;
  /** The edge of the sideways bar; `top` makes it thin. */
  x?: "bottom" | "top";
  /** `hover`: the bars fade in while the pointer is over the element or a bar, and out after it left. */
  reveal?: "always" | "hover";
}

/** Gives `node` overlay scroll bars; it keeps scrolling itself. */
export function overlayScroll(node: HTMLElement, options: OverlayOptions = {}) {
  const parent = node.parentElement;
  if (!parent) return {};
  const top = options.x === "top";
  const hover = options.reveal === "hover";
  let marks: RailMark[] = options.marks ?? [];
  let onmark = options.onmark;
  node.classList.add("ovs");
  const rails = {} as Record<Axis, { rail: HTMLDivElement; thumb: HTMLDivElement }>;
  for (const axis of ["y", "x"] as Axis[]) {
    const rail = document.createElement("div");
    rail.className = `ovs-rail ovs-${axis}${axis === "x" && top ? " ovs-top" : ""}${hover ? " ovs-hover" : ""}`;
    rail.setAttribute("aria-hidden", "true");
    const thumb = document.createElement("div");
    thumb.className = "ovs-thumb";
    rail.append(thumb);
    node.after(rail);
    rails[axis] = { rail, thumb };
    grab(axis, thumb);
  }

  /** The thumb of `axis` on its rail, or `null` when nothing scrolls that way. The sideways rail ends where the up
   *  and down bar begins: drawing and dragging both measure along this one length. */
  function thumbAt(axis: Axis): { from: number; size: number; track: number } | null {
    const vertical = thumbOf(node.clientHeight, node.clientHeight, node.scrollHeight, node.scrollTop);
    if (axis === "y") return vertical && { ...vertical, track: node.clientHeight };
    const track = node.clientWidth - (vertical ? RAIL : 0);
    const horizontal = thumbOf(track, node.clientWidth, node.scrollWidth, node.scrollLeft);
    return horizontal && { ...horizontal, track };
  }

  let frame = 0;
  function update() {
    frame = 0;
    if (!node.isConnected) return;
    // Where the element's inside is, in the coordinates of the rails' containing block; a fixed element (a popup)
    // gets fixed rails above it.
    const style = getComputedStyle(node);
    const fixed = style.position === "fixed";
    const z = Number.parseInt(style.zIndex, 10);
    let x = 0;
    let y = 0;
    if (!fixed) {
      // The rails are siblings of the element, so they lie in its containing block; a hidden rail has no offset
      // parent, and the first bar after the content grew would land elsewhere.
      const base = node.offsetParent;
      if (base instanceof HTMLElement) {
        const r = base.getBoundingClientRect();
        x = r.left + base.clientLeft - base.scrollLeft;
        y = r.top + base.clientTop - base.scrollTop;
      }
    }
    const rect = node.getBoundingClientRect();
    const inside = rect.top - y + node.clientTop;
    const left = rect.left - x + node.clientLeft;
    const vertical = thumbAt("y");
    const horizontal = thumbAt("x");
    for (const at of [rails.y, rails.x]) {
      at.rail.style.position = fixed ? "fixed" : "absolute";
      at.rail.style.zIndex = Number.isFinite(z) ? String(z + 1) : "";
    }
    place(rails.y, vertical, { left: left + node.clientWidth - RAIL, top: inside, width: RAIL, height: node.clientHeight }, "y");
    drawMarks();
    const breadth = top ? THIN_RAIL : RAIL;
    place(
      rails.x,
      horizontal,
      { left, top: top ? inside : inside + node.clientHeight - breadth, width: node.clientWidth - (vertical ? RAIL : 0), height: breadth },
      "x",
    );
  }

  function place(
    at: { rail: HTMLDivElement; thumb: HTMLDivElement },
    thumb: { from: number; size: number } | null,
    box: { left: number; top: number; width: number; height: number },
    axis: Axis,
  ) {
    at.rail.hidden = thumb === null && !(axis === "y" && marks.length > 0);
    if (!thumb) {
      if (axis === "y") at.thumb.style.display = "none";
      else return;
    }
    if (thumb) at.thumb.style.display = "";
    const style = at.rail.style;
    style.left = `${box.left}px`;
    style.top = `${box.top}px`;
    style.width = `${box.width}px`;
    style.height = `${box.height}px`;
    if (!thumb) return;
    at.thumb.style.transform = axis === "y" ? `translateY(${thumb.from}px)` : `translateX(${thumb.from}px)`;
    if (axis === "y") at.thumb.style.height = `${thumb.size}px`;
    else at.thumb.style.width = `${thumb.size}px`;
  }

  // Scrolling to a problem redraws the rail. Keep the stroke the user pressed as the popup's anchor.
  const strokes = new Map<string, HTMLDivElement>();
  function drawMarks() {
    const rail = rails.y.rail;
    const remaining = new Set(strokes.keys());
    const height = node.clientHeight;
    for (const mark of marks) {
      remaining.delete(mark.key);
      let stroke = strokes.get(mark.key);
      if (!stroke) {
        const node = document.createElement("div");
        node.dataset.key = mark.key;
        node.addEventListener("pointerdown", (event) => {
          event.preventDefault();
          event.stopPropagation();
          onmark?.(mark.key, node);
        });
        rail.append(node);
        strokes.set(mark.key, node);
        stroke = node;
      }
      stroke.className = `ovs-mark ovs-mark-${mark.severity}`;
      stroke.style.top = `${Math.max(0, Math.min(height - 3, mark.at * height - 1))}px`;
    }
    for (const key of remaining) {
      strokes.get(key)?.remove();
      strokes.delete(key);
    }
  }

  function schedule() {
    if (frame === 0) frame = requestAnimationFrame(update);
  }

  /** Drag and wheel input on a thumb scroll the original element. */
  function grab(axis: Axis, thumb: HTMLDivElement) {
    thumb.addEventListener("pointerdown", (event) => {
      if (event.button !== 0) return;
      event.preventDefault();
      event.stopPropagation();
      thumb.classList.add("held");
      const start = axis === "y" ? event.clientY : event.clientX;
      const from = thumbAt(axis);
      if (!from) return;
      const move = (e: PointerEvent) => {
        const at = from.from + (axis === "y" ? e.clientY : e.clientX) - start;
        if (axis === "y") node.scrollTop = offsetOf(from.track, node.clientHeight, node.scrollHeight, at, from.size);
        else node.scrollLeft = offsetOf(from.track, node.clientWidth, node.scrollWidth, at, from.size);
      };
      followPress(event, move, () => thumb.classList.remove("held"));
    });
    thumb.addEventListener(
      "wheel",
      (event) => {
        event.preventDefault();
        const by = wheelPixels(event, node);
        node.scrollBy({ left: by.x, top: by.y });
      },
      { passive: false },
    );
  }

  // Shown on hover: while the pointer is over the element or a rail, a little longer after it left.
  let linger = 0;
  const reveal = (on: boolean) => {
    if (linger !== 0) clearTimeout(linger);
    linger = 0;
    const set = () => {
      for (const at of [rails.y, rails.x]) at.rail.classList.toggle("shown", on);
    };
    if (on) set();
    else linger = window.setTimeout(set, LINGER_MS);
  };
  const enter = () => reveal(true);
  const leave = () => reveal(false);
  if (hover) {
    for (const element of [node, rails.y.rail, rails.x.rail]) {
      element.addEventListener("pointerenter", enter);
      element.addEventListener("pointerleave", leave);
    }
  }

  node.addEventListener("scroll", schedule, { passive: true });
  const resized = typeof ResizeObserver === "function" ? new ResizeObserver(schedule) : null;
  resized?.observe(node);
  resized?.observe(parent);
  // The content grows or shrinks without the element changing size (lists, trees, source text).
  const changed = typeof MutationObserver === "function" ? new MutationObserver(schedule) : null;
  changed?.observe(node, { childList: true, subtree: true, attributes: true, attributeFilter: ["style"] });
  schedule();

  return {
    update(next: OverlayOptions = {}) {
      marks = next.marks ?? [];
      onmark = next.onmark;
      schedule();
    },
    destroy() {
      if (frame !== 0) cancelAnimationFrame(frame);
      if (linger !== 0) clearTimeout(linger);
      node.removeEventListener("pointerenter", enter);
      node.removeEventListener("pointerleave", leave);
      node.removeEventListener("scroll", schedule);
      resized?.disconnect();
      changed?.disconnect();
      rails.y.rail.remove();
      rails.x.rail.remove();
      node.classList.remove("ovs");
    },
  };
}
