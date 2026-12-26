import { shownAt } from "../fixtures";
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { flushSync } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import EditorArea from "./EditorArea.svelte";
import { entries } from "../actions/menus";
import { mainMenu, windowContext } from "../actions/registry";
import { FOCUS_MENU, TAB_MENU, barContext } from "../actions/tab";
import type { MenuEntry } from "./menu";
import { FOCUS, Workspace } from "./workspace.svelte";
import { cleanUp, projectShell, mountTest } from "../../test/helpers";


// jsdom has no Web Animations; Svelte asks an element for its running ones when it goes.
if (typeof Element.prototype.getAnimations !== "function") Element.prototype.getAnimations = () => [];

afterEach(() => cleanUp());

const MACHINE = { type: "entity", iri: "http://e/Machine" } as const;
const ASSET = { type: "entity", iri: "http://e/Asset" } as const;

/** A workspace with the ontology tabs `o0`, `o1` (the last one active) and the editor area around them. */
function setup(): Workspace {
  mockIPC(() => null, { shouldMockEvents: true });
  mockWindows("main");
  const ws = new Workspace();
  ws.project = {
    revision: 1,
    root: "/p",
    documents: [0, 1].map((id) => ({ id, path: shownAt(`/p/o${id}.ttl`), key: `o${id}.ttl`, name: "", format: "Turtle", keeps_text: true, origin: { type: "Project" } })),
    current: 0,
    name: "p",
    has_settings: true,
  };
  ws.openTab({ type: "ontology", doc: 0 }, "o0", "Ontology");
  ws.openTab({ type: "ontology", doc: 1 }, "o1", "Ontology");
  mountTest(EditorArea, { target: document.body, props: { ws } });
  flushSync();
  return ws;
}

const tabsOf = (ws: Workspace) => ws.editors.group(ws.editors.focused)?.tabs ?? [];

describe("focus mode", () => {
  it("focus_mode_goes_back_when_what_it_shows_is_deleted", () => {
    const ws = setup();
    ws.enterFocus();
    ws.select(MACHINE, "Machine", "Class");
    ws.select(ASSET, "Asset", "Class");
    ws.focusGoBack();
    ws.select(ASSET, "Asset", "Class");
    // Machine is back in the history; Asset shows.
    expect(ws.focusTab?.target).toEqual(ASSET);
    ws.forgetShown((t) => t.type === "entity" && t.iri === ASSET.iri);
    flushSync();
    // Back to Machine, and no way forward to the deleted one.
    expect(ws.focusTab?.target).toEqual(MACHINE);
    expect(ws.focusForward).toEqual([]);
    ws.forgetShown((t) => t.type === "entity" && t.iri === MACHINE.iri);
    expect(ws.focusTab?.target).toEqual({ type: "ontology", doc: 1 });
  });

  it("a_mode_chosen_with_the_buttons_stays_after_a_jump", () => {
    const ws = setup();
    ws.enterFocus();
    ws.revealProblem({ view: { type: "Ontology", doc: 1 }, anchor: null, ids: ["d"], file: null, text: { id: "d", related: null } });
    flushSync();
    const choose = (label: string) => {
      document.querySelector<HTMLButtonElement>(`[aria-label="${label}"]`)!.click();
      flushSync();
    };
    expect(ws.focusTab?.mode).toBe("source");
    choose("Editor");
    expect(ws.pendingReveal).toBeNull();
    choose("Source Text");
    ws.select(ASSET, "Asset", "Class");
    expect(ws.focusTab?.mode).toBe("source");
  });

  it("focus_back_and_forward", () => {
    const ws = setup();
    ws.enterFocus();
    flushSync();
    const back = () => document.querySelector<HTMLButtonElement>('[aria-label="Go Back"]');
    const forward = () => document.querySelector<HTMLButtonElement>('[aria-label="Go Forward"]');
    // Nothing to go to: no buttons.
    expect(back()).toBeNull();
    expect(forward()).toBeNull();
    ws.select(MACHINE, "Machine", "Class");
    ws.select(ASSET, "Asset", "Class");
    flushSync();
    expect(forward()).toBeNull();
    back()?.click();
    flushSync();
    expect(ws.focusTab?.key).toBe("iri:http://e/Machine");
    expect(forward()).not.toBeNull();
    back()?.click();
    flushSync();
    expect(ws.focusTab?.key).toBe("doc:1");
    expect(back()).toBeNull();
    forward()?.click();
    flushSync();
    expect(ws.focusTab?.key).toBe("iri:http://e/Machine");
    // Something new drops what lay ahead.
    ws.select({ type: "ontology", doc: 0 }, "o0", "Ontology");
    flushSync();
    expect(forward()).toBeNull();
    expect(ws.focusBack.map((s) => s.target)).toEqual([{ type: "ontology", doc: 1 }, MACHINE]);
  });

  it("focus_mode_hides_tabs_and_shows_last_selection", () => {
    const ws = setup();
    const tab = ws.tab("doc:1");
    if (tab) tab.mode = "source";
    expect(document.querySelector(".etabs")).not.toBeNull();
    ws.enterFocus();
    flushSync();
    // No tab bars, one surface with its bar; it starts with target and mode of the active tab.
    expect(document.querySelector(".etabs")).toBeNull();
    expect(document.querySelector("[data-focus-surface]")).not.toBeNull();
    expect(document.querySelector('[aria-label="Focus Mode"]')).not.toBeNull();
    expect(ws.focusTab?.key).toBe("doc:1");
    expect(ws.focusTab?.mode).toBe("source");
    expect(ws.active).toBe(FOCUS);
    // A click in a tool window: the surface shows it, in the same mode; the groups stay as they were.
    ws.select(MACHINE, "Machine", "Class");
    expect(ws.focusTab?.key).toBe("iri:http://e/Machine");
    expect(ws.focusTab?.title).toBe("Machine");
    expect(ws.focusTab?.mode).toBe("source");
    expect(tabsOf(ws)).toEqual(["doc:0", "doc:1"]);
    expect(ws.tabs.length).toBe(2);
    // A row dragged from a tool window shows there too.
    const drop = ws.editorDrop;
    drop?.drop({ type: "move", group: "g1", index: 0 }, [{ target: ASSET, title: "Asset", kind: "Class" }]);
    expect(ws.focusTab?.key).toBe("iri:http://e/Asset");
    expect(ws.tabs.length).toBe(2);
    // All three menus reflect the current mode.
    const view = mainMenu(windowContext(ws, null)).find((m) => m.label === "View")?.items ?? [];
    expect(view.find((e) => e.kind === "item" && e.label === "Focus Mode")).toMatchObject({ checked: "✓" });
    const labels = (entries: MenuEntry[]) => entries.filter((e) => e.kind === "item").map((e) => (e.kind === "item" ? e.label : ""));
    ws.shell = projectShell();
    expect(labels(entries(FOCUS_MENU, barContext(ws, ws.focusTab ?? undefined)))).toEqual(["Copy IRI", "Select in Entities Window", "Maximize Editor", "Focus Mode"]);
    const menu = entries(TAB_MENU, { ...barContext(ws, ws.tab("doc:1")), tabs: [], group: ws.editors.focused });
    expect(labels(menu)).toContain("Focus Mode");
    // Its bar lies over the content, not in a row of its own.
    expect(document.querySelector("[data-focus-surface] > .fbar")).not.toBeNull();
  });

  it("focus_mode_is_switched_from_the_menu_of_a_tab_and_of_its_own_bar", () => {
    const ws = setup();
    const toggle = (menu: MenuEntry[]) => {
      const entry = menu.find((e) => e.kind === "item" && e.label === "Focus Mode");
      if (entry?.kind !== "item") throw new Error("missing focus mode");
      entry.run();
    };
    toggle(entries(TAB_MENU, { ...barContext(ws, ws.tab(ws.active)), tabs: [], group: ws.editors.focused }));
    expect(ws.focusMode).toBe(true);
    toggle(entries(FOCUS_MENU, barContext(ws, ws.focusTab ?? undefined)));
    expect(ws.focusMode).toBe(false);
  });

  it("the_shown_entity_is_selected_in_its_window_from_the_focus_mode", () => {
    const ws = setup();
    ws.shell = projectShell();
    ws.enterFocus();
    ws.openTab(MACHINE, "Machine", "Class");
    const menu = entries(FOCUS_MENU, barContext(ws, ws.focusTab ?? undefined));
    const entry = menu.find((e) => e.kind === "item" && e.label === "Select in Entities Window");
    if (entry?.kind !== "item") throw new Error("missing entity action");
    entry.run();
    expect(ws.shell.selectInEntities).toHaveBeenCalledWith(MACHINE.iri);
  });

  it("links_and_double_clicks_do_not_open_tabs", () => {
    const ws = setup();
    ws.closeTab("doc:0");
    ws.enterFocus();
    // A double click, Enter or a Ctrl+click on a reference (all `openTab`): the surface shows it, no tab opens.
    ws.openTab(MACHINE, "Machine", "Class");
    expect(ws.focusTab?.key).toBe("iri:http://e/Machine");
    expect(ws.tabs.map((t) => t.id)).toEqual(["doc:1"]);
    // Tab commands do nothing.
    ws.cycleTab(1);
    expect(ws.reopenClosed()).toBeNull();
    expect(ws.duplicateSplit("doc:1", "right")).toBeNull();
    ws.closeTab(ws.active ?? "");
    expect(ws.focusTab?.key).toBe("iri:http://e/Machine");
    expect(ws.tabs.map((t) => t.id)).toEqual(["doc:1"]);
    expect(ws.closed.length).toBe(1);
    // Ctrl+Alt+E switches the surface.
    ws.toggleMode();
    expect(ws.focusTab?.mode).toBe("source");
  });

  it("exit_opens_shown_as_tab_unless_open", () => {
    const ws = setup();
    ws.enterFocus();
    ws.select(MACHINE, "Machine", "Class");
    ws.toggleMode();
    ws.exitFocus();
    flushSync();
    // What it showed last opens as a tab after the active one, in its mode.
    expect(ws.focusMode).toBe(false);
    expect(ws.focusTab).toBeNull();
    expect(document.querySelector(".etabs")).not.toBeNull();
    expect(tabsOf(ws)).toEqual(["doc:0", "doc:1", "iri:http://e/Machine"]);
    expect(ws.active).toBe("iri:http://e/Machine");
    expect(ws.tab(ws.active)?.mode).toBe("source");
    // Open in the focused group already: that tab becomes active, no second one.
    ws.toggleFocus();
    ws.select({ type: "ontology", doc: 0 }, "o0", "Ontology");
    ws.toggleFocus();
    expect(tabsOf(ws)).toEqual(["doc:0", "doc:1", "iri:http://e/Machine"]);
    expect(ws.active).toBe("doc:0");
    // Nothing shown (no tab when entering): nothing opens.
    ws.closeTabs(tabsOf(ws));
    ws.enterFocus();
    flushSync();
    expect(document.querySelector("[data-focus-surface] .empty")).not.toBeNull();
    ws.exitFocus();
    expect(ws.tabs).toEqual([]);
  });
});
