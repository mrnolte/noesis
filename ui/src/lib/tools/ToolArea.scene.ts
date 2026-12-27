// The stripes beside the tool windows: every button whole at every height, whichever tool windows stand there.

import { createRawSnippet } from "svelte";
import { expect, test } from "vitest";
import { coreMock, LOOKS, mockApp, mounted, settled } from "../scene";
import ToolArea from "./ToolArea.svelte";
import { TOOLS, ToolLayout, type Slot } from "./layout.svelte";

const nothing = createRawSnippet(() => ({ render: () => "<div></div>" }));

/** What of the smallest window is left between its title bar and its status bar. */
const LEAST = 332;

/** The buttons of the left stripe, with all tool windows in `slots` by turns, in an area `height` px high. */
async function stripe(slots: Slot[], height: number, look: (stripe: DOMRect, buttons: DOMRect[]) => void) {
  mockApp(LOOKS[0], coreMock);
  const layout = new ToolLayout();
  TOOLS.forEach(({ id }, i) => {
    layout.moveTo(id, slots[i % slots.length]);
    layout.hide(id);
  });
  await mounted(ToolArea, { layout, editor: nothing, tool: createRawSnippet(() => ({ render: () => "<section></section>" })) }, async () => {
    const app = document.getElementById("app")!;
    app.style.height = `${height}px`;
    app.style.display = "flex";
    await settled();
    const nav = document.querySelector('[data-stripe="left"]')!;
    expect(nav.getBoundingClientRect().height).toBe(height);
    look(nav.getBoundingClientRect(), [...nav.querySelectorAll("button")].map((button) => button.getBoundingClientRect()));
  });
}

for (const slots of [["lt"], ["bl"], ["lt", "lb"], ["lt", "lb", "bl"]] as Slot[][]) {
  test(`all_buttons_of_a_stripe_fit_into_the_smallest_window: ${slots.join(" ")}`, async () => {
    await stripe(slots, LEAST, (area, buttons) => {
      expect(buttons.length).toBe(TOOLS.length);
      buttons.forEach((button, i) => {
        expect(button.bottom, `button ${i} ends in the stripe`).toBeLessThanOrEqual(area.bottom);
        expect(button.top, `button ${i} is below the one before`).toBeGreaterThanOrEqual(i === 0 ? area.top : buttons[i - 1].bottom);
        expect(button.height, `the height of button ${i}`).toBeGreaterThanOrEqual(24);
      });
    });
  });
}

test("with_room_the_buttons_of_a_stripe_have_their_size_and_distance", async () => {
  await stripe(["lt", "lb", "bl"], 700, (area, buttons) => {
    expect(buttons.map((button) => button.height)).toEqual(TOOLS.map(() => 30));
    const top = (i: number) => buttons[i].top - area.top;
    // Four at the top, the line, four below it, three at the bottom.
    expect([0, 1, 2, 3].map(top)).toEqual([2, 38, 74, 110]);
    expect([4, 5, 6, 7].map(top)).toEqual([157, 193, 229, 265]);
    expect([8, 9, 10].map((i) => area.bottom - buttons[i].bottom)).toEqual([78, 42, 6]);
  });
});
