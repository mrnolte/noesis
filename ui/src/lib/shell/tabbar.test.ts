import { shownAt } from "../fixtures";
import { mockIPC } from "@tauri-apps/api/mocks";
import { flushSync, tick } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { ProjectInfo } from "../api/bindings";
import type { MenuEntry } from "./menu";
import { icons, placeIcons } from "../icons";
import { entries } from "../actions/menus";
import { app } from "../actions/platform.svelte";
import { copyPath, TAB_MENU, barContext } from "../actions/tab";
import { grow, hiddenTabs, motion, overflowMenu, revealScroll, tabsToClose, toggleCorners, type BarTab } from "./tabbar";
import TabBar from "./TabBar.svelte";
import { PREVIEW, Workspace } from "./workspace.svelte";
import { cleanUp, mountTest, noticeText, projectShell, stubClipboard } from "../../test/helpers";

const restore: (() => void)[] = [];

// jsdom has no Web Animations; Svelte asks an element for its running ones when it goes.
if (typeof Element.prototype.getAnimations !== "function") Element.prototype.getAnimations = () => [];

afterEach(() =>
  cleanUp({
    afterUnmount: () => {
      for (const undo of restore.splice(0)) undo();
    },
  }),
);

/** Replaces a property of `target` for one test. */
function stub(target: object, name: string, descriptor: PropertyDescriptor) {
  const old = Object.getOwnPropertyDescriptor(target, name);
  Object.defineProperty(target, name, { configurable: true, ...descriptor });
  restore.push(() => {
    if (old) Object.defineProperty(target, name, old);
    else delete (target as Record<string, unknown>)[name];
  });
}

function project(docs: number[]): ProjectInfo {
  return {
    revision: 1,
    root: "/p",
    documents: docs.map((id) => ({ id, path: shownAt(`/p/o${id}.ttl`, "/p"), key: `o${id}.ttl`, name: "", format: "Turtle", keeps_text: true, origin: { type: "Project" } })),
    current: docs[0] ?? null,
    name: "p",
    has_settings: true,
  };
}

/** A workspace with the ontology tabs `o0` … `o<n-1>` in one group, the last one active. */
function workspace(n: number): Workspace {
  const ws = new Workspace();
  ws.project = project([...Array(n).keys()]);
  for (let i = 0; i < n; i++) ws.openTab({ type: "ontology", doc: i }, `o${i}`, "Ontology");
  return ws;
}

function bar(ws: Workspace, group = ws.editors.focused) {
  const g = ws.editors.group(group);
  if (!g) throw new Error(`no group ${group}`);
  const target = document.createElement("div");
  target.dataset.group = group;
  document.body.append(target);
  mountTest(TabBar, { target, props: { ws, group: g } });
  flushSync();
  return target;
}

function item(entries: MenuEntry[], label: string): Extract<MenuEntry, { kind: "item" }> {
  const entry = entries.find((e) => e.kind === "item" && e.label === label);
  if (!entry || entry.kind !== "item") throw new Error(`no entry ${label}`);
  return entry;
}

function menuItem(label: string): HTMLButtonElement {
  const button = [...document.querySelectorAll<HTMLButtonElement>(".menu-pop .mi")].find((b) => b.textContent?.includes(label));
  if (!button) throw new Error(`no menu item ${label}`);
  return button;
}

const tabsOf = (ws: Workspace, group = ws.editors.focused) => ws.editors.group(group)?.tabs ?? [];

/** The tab menu of `ws` for its tab `id`, with `tabs` as its bar (by default the focused group). */
function tabMenu(ws: Workspace, id: string, tabs?: BarTab[]): MenuEntry[] {
  const bar = tabs ?? tabsOf(ws).map((t) => ({ id: t, pinned: ws.editors.isPinned(t), dirty: false, readOnly: false }));
  return entries(TAB_MENU, { ...barContext(ws, ws.tab(id)), tabs: bar, group: ws.editors.focused });
}

const labels = (menu: MenuEntry[]) => menu.flatMap((e) => (e.kind === "item" ? [e.label] : []));

describe("tab bar", () => {
  it("tab_shows_badge_lock_dirty_and_close", () => {
    mockIPC(() => null);
    const ws = workspace(2);
    const tab = ws.tab("doc:0");
    if (!tab) throw new Error("no tab");
    tab.readOnly = true;
    tab.dirty = true;
    const target = bar(ws);
    const cell = target.querySelector('[data-tab="doc:0"]');
    // An icon instead of a letter.
    expect(cell?.querySelector(".kb-Ontology")?.textContent).toBe("");
    expect(cell?.querySelector('[aria-label="Read-Only"]')).not.toBeNull();
    expect(cell?.querySelector('[aria-label="Unsaved Changes"]')).not.toBeNull();
    expect(cell?.querySelector(".tab.ro")).not.toBeNull();
    expect(target.querySelector('[data-tab="doc:1"] [aria-label="Read-Only"]')).toBeNull();
    // The active tab shows its close button; the others on hover (CSS).
    expect(target.querySelector('[data-tab="doc:1"] .tab.on [aria-label="Close o1"]')).not.toBeNull();
  });

  it("active_tab_is_pressed_and_seamless", () => {
    mockIPC(() => null);
    const ws = workspace(3);
    ws.editors.split("doc:2", "g1", "right");
    ws.editors.focus("g1");
    const left = bar(ws, "g1");
    const right = bar(ws, "g2");
    expect(left.querySelectorAll('[aria-selected="true"]').length).toBe(1);
    expect(right.querySelectorAll('[aria-selected="true"]').length).toBe(1);
    expect(left.querySelector('[aria-selected="true"]')?.closest("[data-tab]")?.getAttribute("data-tab")).toBe("doc:1");
    // Seamless (on, framed) in both groups, without a focus color; the first tab ends flush left.
    expect(left.querySelectorAll(".tab.on .frame").length).toBe(1);
    expect(right.querySelectorAll(".tab.on .frame").length).toBe(1);
    expect(left.querySelector(".tab.on")?.classList.contains("first")).toBe(false);
    expect(right.querySelector(".tab.on")?.classList.contains("first")).toBe(true);
    // Between two inactive tabs only: a separator.
    expect(left.querySelectorAll(".etab.sep").length).toBe(0);
    // Roving focus: only the active tab is in the tab order.
    expect([...left.querySelectorAll('[role="tab"]')].map((b) => b.getAttribute("tabindex"))).toEqual(["-1", "0"]);
  });

  it("overflow_lists_hidden_left_and_right_without_a_count", async () => {
    // Five tabs of 100 px, 2 px apart; the strip shows 0..250, scrolled by 50: tab 0 is cut on the left, tab 2 on
    // the right, tabs 3 and 4 not shown.
    const rects = [0, 102, 204, 306, 408].map((x) => ({ x, w: 100 }));
    expect(hiddenTabs(rects, { x: 50, w: 250 })).toEqual({ left: [0], right: [2, 3, 4] });
    expect(hiddenTabs(rects, { x: 0, w: 600 })).toEqual({ left: [], right: [] });
    const entries = overflowMenu(
      [{ id: "a", title: "a", kind: "Ontology" }],
      [{ id: "c", title: "Machine", kind: "Class" }],
      vi.fn(),
    );
    expect(entries.map((e) => (e.kind === "heading" || e.kind === "item" ? `${e.kind}:${e.label}` : e.kind))).toEqual([
      "heading:Left",
      "item:a",
      "heading:Right",
      "item:Machine",
    ]);
    expect(item(entries, "Machine").badge).toEqual({ letter: "C", kind: "Class" });

    mockIPC(() => null);
    const ws = workspace(5);
    ws.active = "doc:0";
    const cells = (e: HTMLElement) => [...(e.parentElement?.children ?? [])].filter((c) => c.classList.contains("etab"));
    stub(HTMLElement.prototype, "offsetWidth", { get: () => 100 });
    stub(HTMLElement.prototype, "offsetLeft", {
      get(this: HTMLElement) {
        return cells(this).indexOf(this) * 102;
      },
    });
    stub(HTMLElement.prototype, "clientWidth", { get: () => 250 });
    const target = bar(ws);
    await tick();
    await tick();
    const more = target.querySelector<HTMLButtonElement>('[title="Hidden Tabs"]');
    // No number on the button.
    expect(more?.getAttribute("aria-label")).toBe("Hidden Tabs");
    expect(more?.textContent).toBe("");
    more?.click();
    flushSync();
    expect([...document.querySelectorAll(".menu-pop .mlab")].map((h) => h.textContent)).toEqual(["Right"]);
    expect([...document.querySelectorAll(".menu-pop .mi .t")].map((t) => t.textContent)).toEqual(["o2", "o3", "o4"]);
  });

  it("drag_preview_in_gap_and_scrolls_to_it", async () => {
    mockIPC(() => null);
    const ws = workspace(5);
    ws.active = "doc:0";
    stub(HTMLElement.prototype, "offsetWidth", { get: () => 100 });
    stub(HTMLElement.prototype, "clientWidth", { get: () => 250 });
    const scrolled: number[] = [];
    stub(HTMLElement.prototype, "scrollTo", {
      value(this: HTMLElement, options: ScrollToOptions) {
        scrolled.push(options.left ?? 0);
      },
    });
    const g = ws.editors.group("g1");
    if (!g) throw new Error("no group");
    const target = document.createElement("div");
    document.body.append(target);
    expect(bar(ws).querySelector(".gap-tab")).toBeNull();
    // Over the end of the bar: the picture of the tab stands behind the last one, and the strip scrolls to it.
    const gap = { index: 5, width: 100, title: "Machine", letter: "C", badge: "kb-Class" };
    mountTest(TabBar, { target, props: { ws, group: g, gap } });
    flushSync();
    await tick();
    const picture = target.querySelector<HTMLElement>(".gap-tab");
    expect(picture?.textContent).toContain("Machine");
    expect(picture?.querySelector(".kb-Class")?.textContent).toBe("C");
    // The tabs have no gap between them.
    expect(picture?.style.left).toBe("500px");
    expect(scrolled.at(-1)).toBe(350);
    expect(target.querySelector<HTMLElement>(".end")?.style.width).toBe("100px");
  });

  it("the_wheel_scrolls_the_strip_by_its_unit", async () => {
    mockIPC(() => null);
    const ws = workspace(5);
    stub(HTMLElement.prototype, "clientWidth", { get: () => 250 });
    stub(HTMLElement.prototype, "scrollWidth", { get: () => 1000 });
    const strip = bar(ws).querySelector<HTMLElement>(".tstrip");
    if (!strip) throw new Error("no strip");
    let left = 0;
    Object.defineProperty(strip, "scrollLeft", { configurable: true, get: () => left, set: (v: number) => (left = v) });
    strip.style.lineHeight = "20px";
    const turn = (deltaY: number, deltaMode: number) => strip.dispatchEvent(new WheelEvent("wheel", { deltaY, deltaMode, cancelable: true, bubbles: true }));
    turn(30, WheelEvent.DOM_DELTA_PIXEL);
    expect(left).toBe(30);
    turn(3, WheelEvent.DOM_DELTA_LINE);
    expect(left).toBe(90);
    turn(1, WheelEvent.DOM_DELTA_PAGE);
    expect(left).toBe(340);
  });

  it("overflow_entry_activates_and_scrolls_into_view", async () => {
    // Scrolled as little as it can: a tab right of the view ends at its right edge, one left of it starts there.
    expect(revealScroll({ x: 408, w: 100 }, { x: 0, w: 250 })).toBe(258);
    expect(revealScroll({ x: 102, w: 100 }, { x: 150, w: 250 })).toBe(102);
    expect(revealScroll({ x: 102, w: 100 }, { x: 50, w: 250 })).toBe(50);

    mockIPC(() => null);
    const ws = workspace(5);
    ws.active = "doc:0";
    const cells = (e: HTMLElement) => [...(e.parentElement?.children ?? [])].filter((c) => c.classList.contains("etab"));
    stub(HTMLElement.prototype, "offsetWidth", { get: () => 100 });
    stub(HTMLElement.prototype, "offsetLeft", {
      get(this: HTMLElement) {
        return cells(this).indexOf(this) * 102;
      },
    });
    stub(HTMLElement.prototype, "clientWidth", { get: () => 250 });
    const scrolled: number[] = [];
    stub(HTMLElement.prototype, "scrollTo", {
      value(this: HTMLElement, options: ScrollToOptions) {
        scrolled.push(options.left ?? 0);
      },
    });
    const target = bar(ws);
    await tick();
    await tick();
    target.querySelector<HTMLButtonElement>('[title="Hidden Tabs"]')?.click();
    flushSync();
    menuItem("o4").click();
    flushSync();
    expect(ws.active).toBe("doc:4");
    // o4 spans 408..508: the strip scrolls to 274 to show it wholly, clear of the shade at the right (16 px).
    expect(scrolled).toContain(274);
  });

  it("close_others_to_the_right_read_only_all", () => {
    const tabs: BarTab[] = [
      { id: "a", pinned: false, dirty: true, readOnly: false },
      { id: "b", pinned: false, dirty: false, readOnly: true },
      { id: "c", pinned: false, dirty: false, readOnly: false },
      { id: "d", pinned: false, dirty: false, readOnly: true },
    ];
    expect(tabsToClose(tabs, "b", "others")).toEqual(["a", "c", "d"]);
    expect(tabsToClose(tabs, "b", "left")).toEqual(["a"]);
    expect(tabsToClose(tabs, "b", "right")).toEqual(["c", "d"]);
    expect(tabsToClose(tabs, "b", "unmodified")).toEqual(["b", "c", "d"]);
    expect(tabsToClose(tabs, "b", "readOnly")).toEqual(["b", "d"]);
    expect(tabsToClose(tabs, "b", "all")).toEqual(["a", "b", "c", "d"]);

    // Only in the tab's own group.
    mockIPC(() => null);
    const ws = workspace(4);
    ws.editors.split("doc:3", "g1", "right");
    const left = bar(ws, "g1");
    bar(ws, "g2");
    left.querySelector('[data-tab="doc:1"]')?.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 50, clientY: 20 }));
    flushSync();
    menuItem("Close All Tabs").click();
    flushSync();
    expect(ws.tabs.map((t) => t.id)).toEqual(["doc:3"]);
    expect(tabsOf(ws, "g2")).toEqual(["doc:3"]);
  });

  it("menu_disables_entries_without_effect", () => {
    // At the last tab nothing is to the right; with nothing closed, Reopen does nothing. Split copies the tab, so it
    // works always, also for a group's only tab.
    app.info = { version: "", platform: "windows", developer: false };
    mockIPC(() => null);
    const ws = workspace(4);
    // Not remembered: nothing to reopen yet.
    ws.closeTab("doc:3", false);
    const last = tabMenu(ws, "doc:2", [{ id: "doc:2", pinned: false, dirty: false, readOnly: false }]);
    expect(item(last, "Close Tabs to the Right").disabled).toBe(true);
    expect(item(last, "Close Tabs to the Left").disabled).toBe(true);
    expect(item(last, "Reopen Closed Tab").disabled).toBe(true);
    expect(item(last, "Split Right").disabled).toBe(false);
    expect(item(last, "Split Down").disabled).toBe(false);
    expect(item(last, "Close Read-Only Tabs").disabled).toBe(true);
    expect(item(last, "Close Tab").shortcut).toBe("Ctrl+F4");
    expect(item(tabMenu(ws, "doc:2"), "Close Tabs to the Left").disabled).toBe(false);
    ws.openTab({ type: "ontology", doc: 3 }, "o3", "Ontology");
    ws.closeTab("doc:3");
    const first = tabMenu(ws, "doc:0", tabsOf(ws).map((id) => ({ id, pinned: false, dirty: false, readOnly: false })));
    expect(item(first, "Close Tabs to the Left").disabled).toBe(true);
    expect(item(first, "Reopen Closed Tab").disabled).toBe(false);
    // An entity tab: no path and no file to select; an editor window: no tool windows to hide.
    ws.openTab({ type: "entity", iri: "http://e/A" }, "A", "Class");
    const entity = tabMenu(ws, "iri:http://e/A");
    expect(labels(entity).filter((l) => ["Copy Path", "Select in Project Window", "Maximize Editor"].includes(l))).toEqual([]);
    expect(item(entity, "Copy IRI").disabled).toBe(false);
    // Only a project window selects in its tool windows: the entity of an entity tab, the file of an ontology tab.
    expect(labels(entity)).not.toContain("Select in Entities Window");
    ws.shell = projectShell();
    expect(item(tabMenu(ws, "iri:http://e/A"), "Select in Entities Window").disabled).toBe(false);
    expect(labels(tabMenu(ws, "doc:0"))).not.toContain("Select in Entities Window");
    expect(item(tabMenu(ws, "doc:0"), "Select in Project Window").disabled).toBe(false);
    ws.shell = projectShell(true);
    expect(item(tabMenu(ws, "doc:0"), "Restore Layout").shortcut).toBe("Ctrl+Shift+F12");
  });

  it("context_menu_acts_on_clicked_tab", () => {
    mockIPC(() => null);
    const ws = workspace(3);
    expect(ws.active).toBe("doc:2");
    const target = bar(ws);
    target.querySelector('[data-tab="doc:0"]')?.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 40, clientY: 20 }));
    flushSync();
    expect(document.querySelector('.menu-pop[aria-label="Tab Actions"]')).not.toBeNull();
    menuItem("Close Other Tabs").click();
    flushSync();
    expect(ws.tabs.map((t) => t.id)).toEqual(["doc:0"]);
    expect(document.querySelector(".menu-pop")).toBeNull();
    // The ⋮ menu acts on the active tab.
    ws.openTab({ type: "ontology", doc: 1 }, "o1", "Ontology");
    flushSync();
    target.querySelector<HTMLButtonElement>('[aria-label="Tab Actions"]')?.click();
    flushSync();
    menuItem("Close Other Tabs").click();
    flushSync();
    expect(ws.tabs.map((t) => t.id)).toEqual(["doc:1"]);
  });

  it("reopen_closed_restores_mode_group_and_place", () => {
    mockIPC(() => null);
    const ws = workspace(4);
    ws.editors.split("doc:3", "g1", "right");
    ws.openTab({ type: "ontology", doc: 3 }, "o3", "Ontology");
    const tab = ws.tab("doc:1");
    if (tab) tab.mode = "source";
    ws.editors.focus("g2");
    ws.closeTab("doc:1");
    expect(ws.closed.at(-1)).toMatchObject({ target: { type: "ontology", doc: 1 }, title: "o1", mode: "source", group: "g1", index: 1 });
    expect(ws.reopenable).toBe(true);
    expect(ws.reopenClosed()).toBe("doc:1");
    expect(tabsOf(ws, "g1")).toEqual(["doc:0", "doc:1", "doc:2"]);
    expect(ws.tab("doc:1")?.mode).toBe("source");
    expect(ws.active).toBe("doc:1");
    expect(ws.reopenable).toBe(false);
    expect(ws.reopenClosed()).toBeNull();
  });

  it("reopen_after_close_all_in_reverse_order", () => {
    mockIPC(() => null);
    const ws = workspace(4);
    ws.closeTabs(["doc:0", "doc:1", "doc:2", "doc:3"]);
    expect(ws.tabs).toEqual([]);
    // From the left: each one at its place.
    expect(ws.reopenClosed()).toBe("doc:0");
    expect(ws.reopenClosed()).toBe("doc:1");
    expect(tabsOf(ws)).toEqual(["doc:0", "doc:1"]);
    expect(ws.reopenClosed()).toBe("doc:2");
    expect(ws.reopenClosed()).toBe("doc:3");
    expect(tabsOf(ws)).toEqual(["doc:0", "doc:1", "doc:2", "doc:3"]);
    // Close Other Tabs of doc:1, then back.
    ws.closeTabs(["doc:0", "doc:2", "doc:3"]);
    while (ws.reopenClosed() !== null);
    expect(tabsOf(ws)).toEqual(["doc:0", "doc:1", "doc:2", "doc:3"]);
    // At most 30.
    for (let i = 0; i < 20; i++) {
      ws.closeTab("doc:0");
      ws.reopenClosed();
      ws.closeTab("doc:1");
      ws.openTab({ type: "ontology", doc: 1 }, "o1", "Ontology");
    }
    expect(ws.closed.length).toBeLessThanOrEqual(30);
  });

  it("reopen_skips_open_and_removed_documents", () => {
    mockIPC(() => null);
    const ws = workspace(3);
    ws.closeTab("doc:0");
    ws.closeTab("doc:1");
    ws.closeTab("doc:2");
    // doc:2 is open again; doc:1 left the project (by its id, whatever its file is called now).
    ws.openTab({ type: "ontology", doc: 2 }, "o2", "Ontology");
    if (ws.project) ws.project = { ...ws.project, documents: ws.project.documents.filter((d) => d.id !== 1) };
    expect(ws.reopenClosed()).toBe("doc:0");
    expect(ws.closed).toEqual([]);
    // Another project: the stack goes.
    ws.closeTab("doc:0");
    ws.closeTab("doc:2");
    expect(ws.closed.length).toBe(2);
    (ws as unknown as { reset(revision: number): void }).reset(5);
    expect(ws.closed).toEqual([]);
  });

  it("reopen_falls_back_to_focused_group", () => {
    mockIPC(() => null);
    const ws = workspace(3);
    ws.editors.split("doc:2", "g1", "right");
    // The right group goes with its only tab.
    ws.closeTab("doc:2");
    expect(ws.editors.groups.map((g) => g.id)).toEqual(["g1"]);
    expect(ws.reopenClosed()).toBe("doc:2");
    expect(tabsOf(ws, "g1")).toEqual(["doc:0", "doc:1", "doc:2"]);
  });

  it("split_duplicates_tab", () => {
    mockIPC(() => null);
    const ws = workspace(3);
    const tab = ws.tab("doc:2");
    if (tab) {
      tab.mode = "source";
      tab.folding.collapsed.add("header");
    }
    const target = bar(ws);
    target.querySelector<HTMLButtonElement>('[aria-label="Tab Actions"]')?.click();
    flushSync();
    menuItem("Split Right").click();
    flushSync();
    // The tab stays; a copy with the same target, mode and folding opens in the new group.
    expect(ws.editors.root).toMatchObject({ type: "split", dir: "row" });
    expect(tabsOf(ws, "g1")).toEqual(["doc:0", "doc:1", "doc:2"]);
    const copy = ws.tab(tabsOf(ws, "g2")[0]);
    expect(copy?.id).not.toBe("doc:2");
    expect([copy?.key, copy?.mode, copy?.folding.collapsed.has("header")]).toEqual(["doc:2", "source", true]);
    // Its folding is its own.
    copy?.folding.collapsed.delete("header");
    expect(tab?.folding.collapsed.has("header")).toBe(true);
    // Also the only tab of a group splits.
    if (copy) ws.duplicateSplit(copy.id, "bottom");
    expect(ws.editors.groups.length).toBe(3);
    expect(ws.tabs.filter((t) => t.key === "doc:2").length).toBe(3);
  });

  it("same_target_once_per_group", () => {
    mockIPC(() => null);
    const ws = workspace(2);
    const copy = ws.duplicateSplit("doc:1", "right");
    if (!copy) throw new Error("no copy");
    // Opening again activates a tab that shows it in the focused group.
    expect(ws.editors.focused).toBe("g2");
    ws.openTab({ type: "ontology", doc: 1 });
    expect(ws.active).toBe(copy);
    ws.editors.focus("g1");
    ws.openTab({ type: "ontology", doc: 1 });
    expect(ws.active).toBe("doc:1");
    // Moved into a group that shows its target: it goes up in that tab.
    ws.editors.move(copy, "g1", 0);
    ws.settle(copy);
    expect(ws.tab(copy)).toBeUndefined();
    expect(tabsOf(ws, "g1")).toEqual(["doc:0", "doc:1"]);
    expect(ws.active).toBe("doc:1");
    expect(ws.closed).toEqual([]);
    // Dropped from another window where it shows already: that tab becomes active.
    expect(ws.openAt({ type: "ontology", doc: 0 }, { group: "g1", index: 2 })).toBe("doc:0");
    expect(tabsOf(ws, "g1")).toEqual(["doc:0", "doc:1"]);
    // Reopen skips a target that is open anywhere.
    const second = ws.duplicateSplit("doc:0", "right");
    if (second) ws.closeTab(second);
    expect(ws.reopenable).toBe(false);
  });

  it("preview_tab_follows_selection_and_keeps_open", () => {
    mockIPC(() => null);
    const ws = workspace(2);
    // The preview tab shows the last selection.
    ws.select({ type: "entity", iri: "https://w3id.org/acme/mfg#Machine" }, "Machine", "Class");
    const first = ws.openPreview();
    const preview = () => ws.previewTab;
    expect(preview()?.key).toBe("iri:https://w3id.org/acme/mfg#Machine");
    expect(preview()?.title).toBe("Machine");
    expect(ws.active).toBe(first);
    // A selection elsewhere: it shows that, in its place.
    const place = tabsOf(ws).indexOf(first ?? "");
    ws.select({ type: "ontology", doc: 0 }, "o0", "Ontology");
    expect(preview()?.key).toBe("doc:0");
    expect(tabsOf(ws).indexOf(preview()?.id ?? "")).toBe(place);
    // Opening again only activates it; it does not go on the Reopen stack.
    expect(ws.openPreview()).toBe(preview()?.id);
    const menu = labels(tabMenu(ws, preview()?.id ?? ""));
    expect(menu).toContain("Keep Tab Open");
    expect(menu).not.toContain("Open Preview Tab");
    // Keep Tab Open: the group shows doc:0 already, so that one becomes active and the preview goes.
    const id = preview()?.id ?? "";
    ws.keepOpen(id);
    expect(ws.tab(id)).toBeUndefined();
    expect(ws.active).toBe("doc:0");
    // Kept with something new: it stays as a tab of its own.
    ws.select({ type: "entity", iri: "https://w3id.org/acme/mfg#Asset" }, "Asset", "Class");
    const next = ws.openPreview() ?? "";
    ws.keepOpen(next);
    expect(ws.tab(next)?.preview).toBe(false);
    ws.select({ type: "ontology", doc: 1 }, "o1", "Ontology");
    expect(ws.tab(next)?.key).toBe("iri:https://w3id.org/acme/mfg#Asset");
    // Its title is italic.
    const target = bar(ws);
    ws.openPreview();
    flushSync();
    expect(target.querySelectorAll(".tab.preview").length).toBe(1);
    ws.closeTab(ws.previewTab?.id ?? "");
    expect(ws.closed.some((c) => c.target.type === "ontology" && c.target.doc === 1)).toBe(false);
  });

  it("preview_tab_keeps_its_button_on_new_selection", () => {
    mockIPC(() => null);
    const ws = workspace(2);
    ws.select({ type: "entity", iri: "https://w3id.org/acme/mfg#Machine" }, "Machine", "Class");
    const id = ws.openPreview();
    expect(id).toBe(PREVIEW);
    const target = bar(ws);
    const button = target.querySelector(".tab.preview");
    expect(button).not.toBeNull();
    const tab = ws.previewTab;
    if (tab) tab.folding.collapsed.add("declarations");
    // A new selection changes what it shows, not the tab: same id, same place, same button (no closing and opening).
    ws.select({ type: "entity", iri: "https://w3id.org/acme/mfg#Asset" }, "Asset", "Class");
    flushSync();
    expect(ws.previewTab?.id).toBe(PREVIEW);
    expect(ws.previewTab?.key).toBe("iri:https://w3id.org/acme/mfg#Asset");
    expect(target.querySelector(".tab.preview")).toBe(button);
    expect(button?.textContent).toContain("Asset");
    // Folding, scroll position and focus start anew; the mode stays.
    expect([...(ws.previewTab?.folding.collapsed ?? [])]).toEqual(["usages"]);
    expect(ws.previewTab?.scrollTop).toBe(0);
    // Kept open, it keeps its id; the next preview tab gets another one.
    ws.keepOpen(PREVIEW);
    ws.select({ type: "ontology", doc: 1 }, "o1", "Ontology");
    const next = ws.openPreview();
    expect(next).not.toBe(PREVIEW);
    expect(ws.tab(PREVIEW)?.key).toBe("iri:https://w3id.org/acme/mfg#Asset");
  });

  it("split_and_move_to_new_window_from_menu", async () => {
    const calls: [string, unknown][] = [];
    mockIPC((cmd, args) => {
      calls.push([cmd, args]);
      return null;
    });
    const ws = workspace(3);
    const target = bar(ws);
    target.querySelector<HTMLButtonElement>('[aria-label="Tab Actions"]')?.click();
    flushSync();
    menuItem("Split Right").click();
    flushSync();
    expect(ws.editors.root).toMatchObject({ type: "split", dir: "row" });
    expect(ws.tab(tabsOf(ws, "g2")[0])?.key).toBe("doc:2");
    // Move to New Window: the app opens one with the tab, then it goes here without a place on the Reopen stack.
    target.querySelector('[data-tab="doc:0"]')?.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 40, clientY: 20 }));
    flushSync();
    menuItem("Move to New Window").click();
    await vi.waitFor(() => expect(ws.tab("doc:0")).toBeUndefined());
    expect(calls.find(([cmd]) => cmd === "open_editor_window")?.[1]).toMatchObject({
      tabs: [{ target: { type: "Ontology", doc: 0 }, mode: "editor", unsaved: null }],
      at: null,
    });
    expect(ws.closed).toEqual([]);
    // Split Down from the context menu.
    ws.editors.focus("g1");
    ws.openTab({ type: "ontology", doc: 0 }, "o0", "Ontology");
    ws.editors.activate("doc:1");
    flushSync();
    target.querySelector('[data-tab="doc:0"]')?.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 40, clientY: 20 }));
    flushSync();
    menuItem("Split Down").click();
    expect(ws.tab(tabsOf(ws, "g3")[0])?.key).toBe("doc:0");
    expect(ws.editors.groupOf("doc:0")?.id).toBe("g1");
  });

  // Without a `contextmenu` event: not every system sends one for the key.
  it.each([
    ["F10", true],
    ["ContextMenu", false],
  ])("the_menu_of_a_tab_opens_with_the_key_%s_and_takes_the_focus", async (key, shiftKey) => {
    const ws = workspace(3);
    const tab = bar(ws).querySelector<HTMLElement>('[data-tab="doc:0"] [role="tab"]')!;
    tab.focus();
    const event = new KeyboardEvent("keydown", { key, shiftKey, bubbles: true, cancelable: true });
    tab.dispatchEvent(event);
    await vi.waitFor(() => expect(document.querySelector(".menu-pop")?.contains(document.activeElement)).toBe(true));
    // Else the system sends `contextmenu` as well.
    expect(event.defaultPrevented).toBe(true);
    // The menu of the tab with the focus, not of the active one.
    menuItem("Close Tabs to the Right").click();
    expect(ws.tabs.map(({ id }) => id)).toEqual(["doc:0"]);
  });

  it("move_to_opposite_group_only_with_two_groups", () => {
    mockIPC(() => null);
    const ws = workspace(3);
    expect(labels(tabMenu(ws, "doc:0"))).not.toContain("Move to Opposite Group");
    ws.editors.split("doc:2", "g1", "right");
    const left = bar(ws, "g1");
    left.querySelector('[data-tab="doc:0"]')?.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 40, clientY: 20 }));
    flushSync();
    menuItem("Move to Opposite Group").click();
    expect(tabsOf(ws, "g2")).toEqual(["doc:2", "doc:0"]);
    expect(ws.editors.opposite("g1")).toBe("g2");
    ws.editors.split("doc:0", "g1", "bottom");
    expect(ws.editors.groups.length).toBe(3);
    expect(ws.editors.opposite("g2")).toBeNull();
  });

  it("moving_a_tab_shows_where_it_goes", () => {
    mockIPC(() => null);
    for (const [side, there, back] of [["right", "right", "left"], ["bottom", "below", "above"]] as const) {
      const ws = workspace(3);
      ws.editors.split("doc:2", "g1", side);
      const icon = (id: string, group: string, label: string) =>
        item(entries(TAB_MENU, { ...barContext(ws, ws.tab(id)), tabs: [], group }), label).icon;
      expect(icon("doc:0", "g1", "Move to Opposite Group")).toBe(placeIcons[there]);
      expect(icon("doc:2", ws.editors.opposite("g1")!, "Move to Opposite Group")).toBe(placeIcons[back]);
      expect(icon("doc:0", "g1", "Move to New Window")).toBe(icons.arrowSquareOut);
    }
  });

  it("an_action_of_a_tab_has_the_sign_its_button_has_and_no_other_action_has_it", () => {
    mockIPC(() => null);
    const ws = workspace(3);
    let maximized = false;
    ws.shell = { ...projectShell(), maximized: () => maximized };
    ws.editors.split("doc:2", "g1", "right");
    ws.openTab({ type: "entity", iri: "http://e/A" }, "A", "Class");
    const menuOf = (id: string) => entries(TAB_MENU, { ...barContext(ws, ws.tab(id)), tabs: [], group: "g1" });
    const signs = (menu: MenuEntry[]) => menu.flatMap((entry) => ((entry.kind === "item" || entry.kind === "submenu") && entry.icon ? [[entry.label, entry.icon]] : []));
    const signsOf = (id: string) => Object.fromEntries(signs(menuOf(id)));
    expect(signsOf("doc:0")).toEqual({
      "Close Tab": icons.x,
      "Reopen Closed Tab": icons.clockBack,
      "Pin Tab": icons.pin,
      "Split Right": placeIcons.right,
      "Split Down": placeIcons.below,
      "Move to Opposite Group": placeIcons.right,
      "Move to New Window": icons.arrowSquareOut,
      "Copy IRI": icons.copy,
      "Select in Project Window": icons.locate,
      "Order of Rows": icons.sortAscending,
      "Wide Tables": icons.table,
      "Maximize Editor": icons.cornersOut,
    });
    expect(signsOf(ws.active!)["Select in Entities Window"]).toBe(icons.locate);
    maximized = true;
    expect(signsOf("doc:0")["Restore Layout"]).toBe(icons.cornersIn);
    // Split Right and a move to the right both show the right half: where it goes.
    const places: string[] = Object.values(placeIcons);
    for (const id of ["doc:0", ws.active!]) {
      const own = signs(menuOf(id)).map(([, icon]) => icon).filter((icon) => !places.includes(icon));
      expect(new Set(own).size).toBe(own.length);
    }
  });

  it("close_left_and_unmodified_skip_pinned", () => {
    const tabs: BarTab[] = [
      { id: "a", pinned: true, dirty: false, readOnly: true },
      { id: "b", pinned: false, dirty: false, readOnly: true },
      { id: "c", pinned: false, dirty: true, readOnly: false },
    ];
    expect(tabsToClose(tabs, "c", "left")).toEqual(["b"]);
    expect(tabsToClose(tabs, "c", "unmodified")).toEqual(["b"]);
    expect(tabsToClose(tabs, "c", "readOnly")).toEqual(["b"]);
    expect(tabsToClose(tabs, "b", "others")).toEqual(["c"]);
    expect(tabsToClose(tabs, "b", "all")).toEqual(["a", "b", "c"]);
    // A pinned tab shows a pin, which unpins it, instead of a close button.
    mockIPC(() => null);
    const ws = workspace(2);
    ws.editors.pin("doc:1", true);
    const target = bar(ws);
    expect(tabsOf(ws)).toEqual(["doc:1", "doc:0"]);
    expect(target.querySelector('[aria-label="Close o1"]')).toBeNull();
    target.querySelector<HTMLButtonElement>('[aria-label="Unpin o1"]')?.click();
    flushSync();
    expect(ws.editors.isPinned("doc:1")).toBe(false);
    expect(target.querySelector('[aria-label="Close o1"]')).not.toBeNull();
    // The menu says Unpin for a pinned tab.
    ws.editors.pin("doc:1", true);
    expect(item(tabMenu(ws, "doc:1"), "Unpin Tab").kind).toBe("item");
  });

  it("pinned_tabs_stay_in_front_and_reopen_pinned", () => {
    mockIPC(() => null);
    const ws = workspace(4);
    ws.editors.pin("doc:2", true);
    ws.editors.pin("doc:3", true);
    expect(tabsOf(ws)).toEqual(["doc:2", "doc:3", "doc:0", "doc:1"]);
    // A new tab opens behind the pinned ones; dragging keeps pinned and others apart.
    ws.editors.activate("doc:2");
    ws.closeTab("doc:0");
    ws.openTab({ type: "ontology", doc: 0 }, "o0", "Ontology");
    expect(tabsOf(ws)).toEqual(["doc:2", "doc:3", "doc:0", "doc:1"]);
    ws.editors.move("doc:1", "g1", 0);
    expect(tabsOf(ws)).toEqual(["doc:2", "doc:3", "doc:1", "doc:0"]);
    ws.editors.move("doc:2", "g1", 4);
    expect(tabsOf(ws)).toEqual(["doc:3", "doc:2", "doc:1", "doc:0"]);
    // Close and Close All close pinned tabs too; reopened, a tab is pinned again, at its place.
    ws.closeTab("doc:2");
    expect(ws.reopenClosed()).toBe("doc:2");
    expect(ws.editors.isPinned("doc:2")).toBe(true);
    expect(tabsOf(ws)).toEqual(["doc:3", "doc:2", "doc:1", "doc:0"]);
    ws.closeTabs(tabsToClose(ws.tabs.map((t) => ({ id: t.id, pinned: ws.editors.isPinned(t.id), dirty: false, readOnly: false })), "doc:0", "all"));
    expect(ws.tabs).toEqual([]);
    while (ws.reopenClosed() !== null);
    expect(tabsOf(ws)).toEqual(["doc:3", "doc:2", "doc:1", "doc:0"]);
    expect(ws.editors.pinned.sort()).toEqual(["doc:2", "doc:3"]);
  });

  it("copy_iri_and_path", async () => {
    const copied = stubClipboard();
    let iri: string | null = "https://w3id.org/acme/mfg";
    mockIPC((cmd) => (cmd === "view_document" ? { revision: 1, doc: { id: 0, name: "o0", path: "/p/o0.ttl", editable: true, dirty: false, gone: false }, ontology_iri: iri, version_iri: null, format: "Turtle", components: 1 } : null));
    const ws = workspace(1);
    ws.openTab({ type: "entity", iri: "https://w3id.org/acme/mfg#Machine" }, "Machine", "Class");
    await ws.copyIri("iri:https://w3id.org/acme/mfg#Machine");
    await ws.copyIri("doc:0");
    copyPath.run?.(barContext(ws, ws.tab("doc:0")));
    await vi.waitFor(() => expect(copied.length).toBe(3));
    expect(copied).toEqual(["https://w3id.org/acme/mfg#Machine", "https://w3id.org/acme/mfg", "/p/o0.ttl"]);
    // An ontology without an IRI: the status bar says so.
    iri = null;
    await ws.copyIri("doc:0");
    expect(copied.length).toBe(3);
    expect(noticeText(ws)).toBe("No Ontology IRI");
  });

  it("a_refused_copy_is_reported", async () => {
    mockIPC(() => null);
    const ws = workspace(1);
    stubClipboard(new Error("Denied"));
    expect(await ws.copyText("a")).toBe(false);
    expect(ws.error).toBe("Denied");
  });

  it("middle_click_closes_double_click_maximizes", () => {
    mockIPC(() => null);
    const ws = workspace(3);
    const toggle = vi.fn();
    ws.shell = { maximized: () => false, toggleMaximized: toggle, selectInProject: vi.fn(), selectFileInProject: vi.fn(), selectInEntities: vi.fn() };
    const target = bar(ws);
    target.querySelector('[data-tab="doc:0"] [role="tab"]')?.dispatchEvent(new MouseEvent("auxclick", { bubbles: true, button: 1 }));
    flushSync();
    expect(ws.tab("doc:0")).toBeUndefined();
    target.querySelector('[data-tab="doc:1"] [role="tab"]')?.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
    expect(toggle).toHaveBeenCalledOnce();
    // On the free part of the bar too; not on its buttons.
    target.querySelector(".tstrip")?.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
    expect(toggle).toHaveBeenCalledTimes(2);
    target.querySelector('[aria-label="Tab Actions"]')?.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
    expect(toggle).toHaveBeenCalledTimes(2);
  });

  it("keyboard_moves_focus_and_switches_tabs", async () => {
    mockIPC(() => null);
    const ws = workspace(3);
    ws.active = "doc:0";
    const target = bar(ws);
    const tabs = () => [...target.querySelectorAll<HTMLButtonElement>('[role="tab"]')];
    const key = (key: string) => document.activeElement?.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }));
    tabs()[0].focus();
    key("ArrowRight");
    expect(document.activeElement).toBe(tabs()[1]);
    key("ArrowLeft");
    key("ArrowLeft");
    expect(document.activeElement).toBe(tabs()[2]);
    key("Home");
    expect(document.activeElement).toBe(tabs()[0]);
    key("End");
    expect(document.activeElement).toBe(tabs()[2]);
    // The focus alone does not switch; Enter (a click) does.
    expect(ws.active).toBe("doc:0");
    tabs()[2].click();
    expect(ws.active).toBe("doc:2");
    key("Delete");
    flushSync();
    await tick();
    expect(ws.tab("doc:2")).toBeUndefined();
    expect(document.activeElement).toBe(tabs()[1]);
    // Ctrl+Tab and Ctrl+Shift+Tab: next and previous of the focused group, round.
    ws.active = "doc:0";
    ws.cycleTab(1);
    expect(ws.active).toBe("doc:1");
    ws.cycleTab(1);
    expect(ws.active).toBe("doc:0");
    ws.cycleTab(-1);
    expect(ws.active).toBe("doc:1");
  });

  it("view_mode_is_kept_per_tab", () => {
    mockIPC(() => null);
    const ws = new Workspace();
    ws.openTab({ type: "ontology", doc: 3 }, "mfg", "Ontology");
    ws.openTab({ type: "entity", iri: "https://w3id.org/acme/mfg#Machine" }, "Machine", "Class");
    bar(ws);
    const pressed = () => document.querySelector('[aria-label="Source Text"]')?.getAttribute("aria-pressed");
    // Machine to source text (Ctrl+Alt+E), then mfg: still the editor there.
    ws.toggleMode();
    flushSync();
    expect(pressed()).toBe("true");
    ws.active = "doc:3";
    flushSync();
    expect(pressed()).toBe("false");
    ws.active = "iri:https://w3id.org/acme/mfg#Machine";
    flushSync();
    expect(pressed()).toBe("true");
    // Opening a tab again selects it instead of opening a second one; closing selects a neighbour.
    ws.openTab({ type: "ontology", doc: 3 });
    expect(ws.tabs.length).toBe(2);
    expect(ws.active).toBe("doc:3");
    ws.closeTab("doc:3");
    expect(ws.active).toBe("iri:https://w3id.org/acme/mfg#Machine");
    flushSync();
    expect(document.querySelectorAll('[role="tab"]').length).toBe(1);
  });

  it("reduced_motion_tabs_without_animation", () => {
    const node = document.createElement("div");
    stub(Element.prototype, "animate", { value: () => ({}) });
    stub(window, "matchMedia", { value: (query: string) => ({ matches: false, media: query }) });
    expect(motion()).toBe(150);
    expect(grow(node).duration).toBe(150);
    // A drop placed the tab already: it does not grow.
    expect(grow(node, { quiet: true }).duration).toBe(0);
    stub(window, "matchMedia", { value: (query: string) => ({ matches: query.includes("reduce"), media: query }) });
    expect(motion()).toBe(0);
    expect(grow(node).duration).toBe(0);
  });
});

describe("view toggle", () => {
  it("toggle_inner_corners_stay_square", () => {
    // Over the editor button the slide is round on the left only, over the source button on the right only.
    expect(toggleCorners("editor", "5px")).toBe("5px 0 0 5px");
    expect(toggleCorners("source", "5px")).toBe("0 5px 5px 0");
  });
});
