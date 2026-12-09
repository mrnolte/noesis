import { afterEach, describe, expect, it } from "vitest";
import { Dwell } from "./side.svelte";

afterEach(() => {
  document.body.innerHTML = "";
});

describe("list-side popups", () => {
  it("side_popup_ends_with_its_row", async () => {
    const list = document.createElement("div");
    const row = document.createElement("div");
    list.append(row);
    document.body.append(list);
    const dwell = new Dwell();
    dwell.focus({ type: "entity", iri: "https://w3id.org/acme/mfg#Machine" }, row);
    expect(dwell.row).toBe(row);
    // The list's tab goes to the back.
    list.hidden = true;
    await Promise.resolve();
    expect(dwell.target).toBeNull();
    expect(dwell.row).toBeNull();
    list.hidden = false;
    dwell.focus({ type: "entity", iri: "https://w3id.org/acme/mfg#Machine" }, row);
    row.remove();
    await Promise.resolve();
    expect(dwell.target).toBeNull();
  });
});
