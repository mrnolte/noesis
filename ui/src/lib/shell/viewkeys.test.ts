import { afterEach, describe, expect, it } from "vitest";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { viewKeys } from "./viewkeys";
import { Workspace } from "./workspace.svelte";

afterEach(() => clearMocks());

const key = (init: KeyboardEventInit) => new KeyboardEvent("keydown", { cancelable: true, ...init });

describe("keys of the views", () => {
  it("a_window_without_tabs_of_its_own_leaves_the_tab_keys_alone", () => {
    mockIPC(() => null);
    const ws = new Workspace();
    ws.openTab({ type: "entity", iri: "http://e/A" });
    const close = key({ key: "F4", ctrlKey: true });
    expect(viewKeys(ws, close, { tabs: false })).toBe(false);
    expect(viewKeys(ws, key({ key: "Tab", ctrlKey: true }), { tabs: false })).toBe(false);
    expect(viewKeys(ws, key({ key: "T", code: "KeyT", ctrlKey: true, shiftKey: true }), { tabs: false })).toBe(false);
    expect(close.defaultPrevented).toBe(false);
    expect(ws.tabs.map((t) => t.key)).toEqual(["iri:http://e/A"]);
    expect(ws.closed).toEqual([]);
  });

  it("a_window_with_tabs_closes_the_active_one", () => {
    mockIPC(() => null);
    const ws = new Workspace();
    ws.openTab({ type: "entity", iri: "http://e/A" });
    expect(viewKeys(ws, key({ key: "F4", ctrlKey: true }))).toBe(true);
    expect(ws.tabs).toEqual([]);
  });

  it("undo_and_redo_follow_the_letter_on_every_layout", () => {
    const steps: string[] = [];
    mockIPC(() => null);
    const ws = new Workspace();
    ws.step = async (direction) => void steps.push(direction);
    const press = (init: KeyboardEventInit) => viewKeys(ws, key({ ctrlKey: true, ...init }));
    press({ key: "z", code: "KeyZ" });
    press({ key: "Z", code: "KeyZ", shiftKey: true });
    press({ key: "Z", code: "KeyZ" });
    press({ key: "y", code: "KeyY" });
    press({ key: "я", code: "KeyZ" });
    press({ key: "z", code: "KeyW" });
    expect(press({ key: "w", code: "KeyZ" })).toBe(false);
    expect(steps).toEqual(["undo", "redo", "undo", "redo", "undo", "undo"]);
  });
});
