import { describe, expect, it } from "vitest";
import { wheelPixels } from "./wheel";

function element(width: number, height: number, lineHeight = ""): HTMLElement {
  const node = document.createElement("div");
  node.style.lineHeight = lineHeight;
  Object.defineProperty(node, "clientWidth", { value: width });
  Object.defineProperty(node, "clientHeight", { value: height });
  return node;
}

describe("wheel units", () => {
  it("pixels_stay_pixels", () => {
    expect(wheelPixels({ deltaX: 4, deltaY: -30, deltaMode: WheelEvent.DOM_DELTA_PIXEL }, element(100, 200))).toEqual({ x: 4, y: -30 });
  });

  it("lines_take_the_line_height_of_the_element_or_the_default", () => {
    expect(wheelPixels({ deltaX: 0, deltaY: 3, deltaMode: WheelEvent.DOM_DELTA_LINE }, element(100, 200, "20px"))).toEqual({ x: 0, y: 60 });
    expect(wheelPixels({ deltaX: 1, deltaY: 3, deltaMode: WheelEvent.DOM_DELTA_LINE }, element(100, 200, "normal"))).toEqual({ x: 16, y: 48 });
  });

  it("pages_take_the_visible_size_along_the_way_the_element_scrolls", () => {
    const node = element(100, 200);
    expect(wheelPixels({ deltaX: 1, deltaY: -1, deltaMode: WheelEvent.DOM_DELTA_PAGE }, node)).toEqual({ x: 100, y: -200 });
    expect(wheelPixels({ deltaX: 0, deltaY: 1, deltaMode: WheelEvent.DOM_DELTA_PAGE }, node, true)).toEqual({ x: 0, y: 100 });
  });
});
