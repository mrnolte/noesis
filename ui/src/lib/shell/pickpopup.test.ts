// The popup to pick an ontology: filter, full names,
// sign, keys.

import { flushSync, tick } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import PickPopup, { type PickItem } from "./PickPopup.svelte";
import { cleanUp, mountTest } from "../../test/helpers";


afterEach(() => cleanUp());


describe("pill popup", () => {
  function picker() {
    const picked: number[] = [];
    const anchor = document.createElement("button");
    document.body.append(anchor);
    mountTest(PickPopup, {
      target: document.body,
      props: {
        heading: "Move to",
        targets: [{ id: 1, name: "First", tag: "a" }, { id: 2, name: "Second", tag: "b" }],
        extra: [],
        anchor,
        onpick: (item: PickItem) => picked.push(item.id),
        onclose: () => {},
      },
    });
    flushSync();
    return picked;
  }

  it("enter_on_the_focused_ontology_never_picks_another", async () => {
    const picked = picker();
    await tick();
    const second = document.querySelector<HTMLButtonElement>('.pick [data-id="2"]')!;
    second.focus();
    expect(document.activeElement).toBe(second);
    // A synthetic key has no browser default action.
    if (second.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }))) {
      second.click();
    }
    expect(picked).toEqual([2]);
  });

  it("confirming_composition_in_the_filter_does_not_pick_an_ontology", async () => {
    const picked = picker();
    await tick();
    const filter = document.querySelector<HTMLInputElement>('.pick input')!;
    filter.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", isComposing: true, bubbles: true }));
    expect(picked).toEqual([]);
  });

  it("enter_in_the_filter_picks_the_entry_the_arrows_marked", async () => {
    const picked = picker();
    await tick();
    const filter = document.querySelector<HTMLInputElement>(".pick input")!;
    // The test DOM does not scroll.
    for (const option of document.querySelectorAll<HTMLElement>(".mopt")) option.scrollIntoView = () => {};
    filter.focus();
    filter.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true, cancelable: true }));
    flushSync();
    expect(document.querySelector(".mopt.on")?.getAttribute("data-id")).toBe("2");
    // Alt+Enter asks for quick fixes, not for this.
    filter.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", altKey: true, bubbles: true, cancelable: true }));
    expect(picked).toEqual([]);
    filter.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
    expect(picked).toEqual([2]);
  });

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
