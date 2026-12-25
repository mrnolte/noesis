// The pick popup: the ontologies to move to, with an entry that is on, one that is
// blocked and one that is pending, below its anchor, in both themes and languages; the filter has the focus, and the anchor has it
// again once the popup is gone.

import { mount, tick, unmount } from "svelte";
import { expect, test } from "vitest";
import { page } from "vitest/browser";
import { t } from "../i18n/i18n.svelte";
import PickPopup from "./PickPopup.svelte";
import { LOOKS, made, setLook, settled, shoot, target } from "../scene";

for (const look of LOOKS) {
  test(`scene_pick_popup_${look.name}`, async () => {
    setLook(look);
    const app = target();
    const anchor = document.createElement("button");
    anchor.textContent = made("Move to Ontology…", "In Ontologie verschieben …");
    anchor.className = "btn";
    anchor.style.margin = "24px";
    app.append(anchor);
    let instance: ReturnType<typeof mount> | null = mount(PickPopup, {
      target: app,
      props: {
        heading: made("Move to Ontology", "In Ontologie verschieben"),
        targets: [
          { id: 3, name: "mfg", tag: "mfg", on: true },
          { id: 5, name: "mfg-de", tag: "de", pending: true, note: made("unsaved", "ungespeichert") },
          { id: 0, name: "bfo-2020", tag: "bfo", blocked: made("read-only", "schreibgeschützt") },
        ],
        extra: [{ kind: "item", label: t("scope-choose"), run: () => {} }],
        anchor,
        onpick: () => {},
        onclose: () => {},
      },
    });
    try {
      await tick();
      await settled();
      // The filter takes the focus in the real page too, where a panel still hidden would refuse it.
      expect(document.activeElement?.getAttribute("aria-label")).toBe(t("filter-ontologies"));
      await shoot(page.getByRole("dialog"), `pick-popup-${look.name}`);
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
