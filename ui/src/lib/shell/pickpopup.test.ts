// The popup to pick an ontology: filter, full names,
// sign, keys.

import { flushSync, tick } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import PickPopup, { type PickItem } from "./PickPopup.svelte";
import { cleanUp, mountTest } from "../../test/helpers";


afterEach(() => cleanUp());


describe("pill popup", () => {
  it("move_popup_filters_and_marks_imports", async () => {
    const targets: PickItem[] = [
      { id: 1, name: "SOMA-HOME-very-long-ontology-name", tag: "o-1" },
      { id: 2, name: "SOMA-ACT", tag: "o-2", sign: "Needs an Import" },
      { id: 3, name: "DUL", tag: "o-3", blocked: "read-only" },
    ];
    const picked: number[] = [];
    let closed = false;
    // The pick comes while the popup is still open: its caller still has what it was opened for.
    let closedAtPick: boolean | null = null;
    const anchor = document.createElement("button");
    document.body.append(anchor);
    mountTest(PickPopup, {
      target: document.body,
      props: { heading: "Move to", targets, extra: [], anchor, onpick: (t: PickItem) => {
          closedAtPick = closed;
          picked.push(t.id);
        }, onclose: () => (closed = true) },
    });
    flushSync();
    await tick();
    const options = () => [...document.querySelectorAll<HTMLButtonElement>(".mopt")];
    expect(options().map((o) => o.querySelector(".name")?.textContent)).toEqual(["SOMA-HOME-very-long-ontology-name", "SOMA-ACT", "DUL"]);
    // The import sign on the one that needs an import; the blocked one is disabled.
    expect(options()[1].querySelector(".imp")).not.toBeNull();
    expect(options()[0].querySelector(".imp")).toBeNull();
    expect(options()[2].disabled).toBe(true);
    const filter = document.querySelector<HTMLInputElement>('input[aria-label="Filter Ontologies"]');
    if (!filter) throw new Error("no filter");
    expect(document.activeElement).toBe(filter);
    filter.value = "act";
    filter.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    expect(options().map((o) => o.querySelector(".name")?.textContent)).toEqual(["SOMA-ACT"]);
    filter.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    flushSync();
    expect(picked).toEqual([2]);
    expect(closedAtPick).toBe(false);
    expect(closed).toBe(true);
  });
});
