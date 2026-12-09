// The pick popup: the ontologies to move to, with an entry that is on, one that is
// blocked and one that is pending, below its anchor, in both themes; the filter has the focus, and the anchor has it
// again once the popup is gone.

import { mount, tick, unmount } from "svelte";
import { expect, test } from "vitest";
import { page } from "vitest/browser";
import PickPopup from "./PickPopup.svelte";
import { setTheme, settled, shoot, target, THEMES } from "../scene";

for (const theme of THEMES) {
  test(`scene_pick_popup_${theme}`, async () => {
    setTheme(theme);
    const app = target();
    const anchor = document.createElement("button");
    anchor.textContent = "Move to Ontology…";
    anchor.style.margin = "24px";
    app.append(anchor);
    let instance: ReturnType<typeof mount> | null = mount(PickPopup, {
      target: app,
      props: {
        heading: "Move to Ontology",
        targets: [
          { id: 3, name: "mfg", tag: "mfg", on: true },
          { id: 5, name: "mfg-de", tag: "de", pending: true, note: "unsaved" },
          { id: 0, name: "bfo-2020", tag: "bfo", blocked: "read-only" },
        ],
        extra: [{ kind: "item", label: "Choose Ontologies…", run: () => {} }],
        anchor,
        onpick: () => {},
        onclose: () => {},
      },
    });
    try {
      await tick();
      await settled();
      // The filter takes the focus in the real page too, where a panel still hidden would refuse it.
      expect(document.activeElement?.getAttribute("aria-label")).toBe("Filter Ontologies");
      await shoot(page.getByRole("dialog"), `pick-popup-${theme}`);
      // Closed with the focus in it, the popup gives the focus back to its anchor.
      await unmount(instance);
      instance = null;
      expect(document.activeElement).toBe(anchor);
    } finally {
      if (instance) await unmount(instance);
      document.body.innerHTML = "";
    }
  });
}
