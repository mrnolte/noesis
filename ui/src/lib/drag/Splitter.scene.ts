import { expect, test } from "vitest";
import { userEvent } from "vitest/browser";
import { mounted, settled } from "../scene";
import Splitter from "./Splitter.svelte";

test("columns_resize_without_a_visible_divider", async () => {
  let delta = 0;
  await mounted(Splitter, {
    axis: "x", look: "column", title: "Resize", label: "Width", min: 10,
    begin: () => (change: number) => { delta = change; }, reset: () => {},
  }, async () => {
    await settled();
    const edge = document.querySelector<HTMLElement>(".splitter")!;
    expect(getComputedStyle(edge).backgroundImage).toBe("none");
    edge.style.right = "20px";
    await userEvent.hover(edge);
    expect(getComputedStyle(edge).cursor).toBe("col-resize");
    expect(getComputedStyle(edge).backgroundImage).toBe("none");
    edge.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, clientX: 10, buttons: 1 }));
    try {
      window.dispatchEvent(new PointerEvent("pointermove", { clientX: 24, buttons: 1 }));
      await settled();
      expect(delta).toBe(14);
      expect(getComputedStyle(edge).backgroundImage).toBe("none");
    } finally {
      window.dispatchEvent(new PointerEvent("pointerup"));
    }
    edge.focus();
    expect(getComputedStyle(edge).backgroundImage).toBe("none");
  });
});
