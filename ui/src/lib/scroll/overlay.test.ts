import { afterEach, describe, expect, it, vi } from "vitest";
import { overlayScroll } from "./overlay";
import { MIN_THUMB, offsetOf, thumbOf } from "./thumb";

afterEach(() => {
  vi.unstubAllGlobals();
  document.body.replaceChildren();
});

/** An element `sizes` says, with overlay bars, drawn once. */
function scrolled(sizes: Record<string, number>) {
  let render: FrameRequestCallback | undefined;
  vi.stubGlobal("requestAnimationFrame", (callback: FrameRequestCallback) => {
    render = callback;
    return 1;
  });
  vi.stubGlobal("cancelAnimationFrame", vi.fn());
  const parent = document.createElement("div");
  const node = document.createElement("div");
  parent.append(node);
  document.body.append(parent);
  for (const [name, value] of Object.entries(sizes)) Object.defineProperty(node, name, { configurable: true, writable: true, value });
  const action = overlayScroll(node);
  render?.(0);
  const rail = (axis: "x" | "y") => parent.querySelector<HTMLElement>(`.ovs-${axis}`) as HTMLElement;
  const thumb = (axis: "x" | "y") => rail(axis).querySelector<HTMLElement>(".ovs-thumb") as HTMLElement;
  return { node, action, rail, thumb };
}

function press(type: string, x: number, y: number, buttons = type === "pointermove" ? 1 : 0): PointerEvent {
  const event = new MouseEvent(type, { clientX: x, clientY: y, bubbles: true, cancelable: true, button: 0, buttons });
  Object.defineProperty(event, "pointerId", { value: 1 });
  return event as PointerEvent;
}

describe("overlay scroll bars", () => {
  it("the_sideways_thumb_stays_on_its_rail_beside_the_up_and_down_bar", () => {
    const { rail, thumb, action } = scrolled({ clientWidth: 100, clientHeight: 100, scrollWidth: 400, scrollHeight: 400, scrollLeft: 300 });
    const width = Number.parseFloat(rail("x").style.width);
    expect(width).toBe(90);
    const from = Number.parseFloat(thumb("x").style.transform.replace("translateX(", ""));
    expect(from + Number.parseFloat(thumb("x").style.width)).toBeCloseTo(width);
    action.destroy?.();
  });

  it("dragging_the_sideways_thumb_to_the_end_of_its_rail_scrolls_to_the_end", () => {
    const { node, thumb, action } = scrolled({ clientWidth: 100, clientHeight: 100, scrollWidth: 400, scrollHeight: 400, scrollLeft: 0 });
    const grip = thumb("x");
    grip.dispatchEvent(press("pointerdown", 0, 95));
    // The thumb of a 90 px rail ends there after 90 minus its size.
    const size = Number.parseFloat(grip.style.width);
    window.dispatchEvent(press("pointermove", 90 - size, 95));
    window.dispatchEvent(press("pointerup", 90 - size, 95));
    expect(node.scrollLeft).toBeCloseTo(300);
    action.destroy?.();
  });

  it("a_wheel_over_a_thumb_scrolls_by_its_unit", () => {
    const { node, thumb, action } = scrolled({ clientWidth: 100, clientHeight: 200, scrollWidth: 100, scrollHeight: 4000 });
    node.style.lineHeight = "20px";
    const by = vi.fn();
    node.scrollBy = by as typeof node.scrollBy;
    for (const [deltaMode, deltaY] of [
      [WheelEvent.DOM_DELTA_PIXEL, 30],
      [WheelEvent.DOM_DELTA_LINE, 3],
      [WheelEvent.DOM_DELTA_PAGE, 1],
    ]) {
      thumb("y").dispatchEvent(new WheelEvent("wheel", { deltaY, deltaMode, cancelable: true, bubbles: true }));
    }
    expect(by.mock.calls.map(([to]) => to.top)).toEqual([30, 60, 200]);
    action.destroy?.();
  });

  it("thumb_follows_the_scroll_position", () => {
    expect(thumbOf(100, 100, 100, 0)).toBeNull();
    expect(thumbOf(100, 100, 400, 0)).toEqual({ from: 0, size: 25 });
    expect(thumbOf(100, 100, 400, 300)).toEqual({ from: 75, size: 25 });
    // A long list still has a thumb to grab.
    expect(thumbOf(100, 100, 100_000, 0)?.size).toBe(MIN_THUMB);
  });

  it("dragging_the_thumb_maps_back_to_the_offset", () => {
    expect(offsetOf(100, 100, 400, 75, 25)).toBe(300);
    expect(offsetOf(100, 100, 400, -10, 25)).toBe(0);
    expect(offsetOf(100, 100, 400, 500, 25)).toBe(300);
  });

  it("rails_sit_beside_the_element_and_go_with_it", () => {
    const parent = document.createElement("div");
    const node = document.createElement("div");
    parent.append(node);
    const action = overlayScroll(node);
    expect(node.classList.contains("ovs")).toBe(true);
    expect(parent.querySelectorAll(".ovs-rail")).toHaveLength(2);
    action.destroy?.();
    expect(parent.querySelectorAll(".ovs-rail")).toHaveLength(0);
    expect(node.classList.contains("ovs")).toBe(false);
  });

  it("tab_strip_bar_lies_at_the_top_and_shows_on_hover", () => {
    vi.useFakeTimers();
    const parent = document.createElement("div");
    const node = document.createElement("div");
    parent.append(node);
    const action = overlayScroll(node, { x: "top", reveal: "hover" });
    const rail = parent.querySelector<HTMLElement>(".ovs-x");
    expect(rail?.classList.contains("ovs-top")).toBe(true);
    expect(rail?.classList.contains("shown")).toBe(false);
    node.dispatchEvent(new PointerEvent("pointerenter"));
    expect(rail?.classList.contains("shown")).toBe(true);
    node.dispatchEvent(new PointerEvent("pointerleave"));
    // It lingers, then fades out.
    expect(rail?.classList.contains("shown")).toBe(true);
    vi.advanceTimersByTime(200);
    expect(rail?.classList.contains("shown")).toBe(false);
    action.destroy?.();
    vi.useRealTimers();
  });
});
