import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { flushSync } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import OpeningArea from "./OpeningArea.svelte";
import { Workspace } from "./workspace.svelte";
import { cleanUp, mountTest } from "../../test/helpers";


afterEach(() => cleanUp());

describe("opening area", () => {
  it("restored_tabs_show_titles_before_load", () => {
    mockIPC(() => null);
    mockWindows("main");
    const ws = new Workspace();
    ws.restoring = [
      { title: "go-base.owl", kind: "Ontology" },
      { title: "membrane", kind: "Class" },
    ];
    mountTest(OpeningArea, { target: document.body, props: { ws, name: "go", oncancel: () => {} } });
    flushSync();
    // Title and badge of each kept tab, the first one active, over the skeleton of the content.
    const tabs = [...document.querySelectorAll(".otabs .tab")];
    expect(tabs.map((t) => t.querySelector(".tl")?.textContent)).toEqual(["go-base.owl", "membrane"]);
    expect(tabs[1].querySelector(".kb")?.classList.contains("kb-Class")).toBe(true);
    expect(tabs[0].classList.contains("on")).toBe(true);
    expect(document.querySelector(".card p")?.textContent).toBe("Opening go…");
  });

  it("focus_mode_skeleton_has_no_tabs", () => {
    mockIPC(() => null);
    mockWindows("main");
    const ws = new Workspace();
    ws.restoring = [{ title: "go-base.owl", kind: "Ontology" }];
    ws.restoringFocus = true;
    mountTest(OpeningArea, { target: document.body, props: { ws, name: "go", oncancel: () => {} } });
    flushSync();
    expect(document.querySelector(".otabs")).toBeNull();
    expect(document.querySelector(".card p")?.textContent).toBe("Opening go…");
  });
});
