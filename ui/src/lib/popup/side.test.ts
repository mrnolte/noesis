import { afterEach, describe, expect, it, vi } from "vitest";
import { uiSettings } from "../settings.svelte";
import { uiSettingsOf } from "../../test/helpers";
import { Dwell } from "./side.svelte";

afterEach(() => {
  document.body.innerHTML = "";
});

describe("list-side popups", () => {
  it.fails("a_removed_row_does_not_open_a_delayed_popup", async () => {
    const previous = uiSettings.current;
    vi.useFakeTimers();
    const dwell = new Dwell();
    try {
      uiSettings.current = uiSettingsOf({ hoverOpenMs: 100 });
      const row = document.createElement("button");
      document.body.append(row);
      dwell.over({ type: "entity", iri: "http://e/Drill" }, row);
      row.remove();
      await vi.advanceTimersByTimeAsync(100);
      expect(dwell.target).toBeNull();
    } finally {
      dwell.leave();
      uiSettings.current = previous;
      vi.useRealTimers();
    }
  });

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
