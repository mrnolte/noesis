// Context popups, context menus and tables of the ontology view.

import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { flushSync } from "svelte";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import type { OntologyView, ReferenceView, Row } from "../api/bindings";
import { mfgView, shownAt } from "../fixtures";
import { dragging } from "../drag/drag.svelte";
import { clearAnswers } from "../popup/answers";
import ValueTypeTag from "../row/ValueTypeTag.svelte";
import OriginLine from "../row/OriginLine.svelte";
import type { MenuEntry } from "../shell/menu";
import { Workspace } from "../shell/workspace.svelte";
import { restoreLook, windowPart } from "../shell/persist.svelte";
import { annotationColumns, PROPERTY_COLUMN, TYPE_COLUMN } from "./columns";
import { targetEntries, viewMenuContext } from "../actions/row";
import { type MenuAction, type MenuTarget, type RowInfo } from "./menus";
import { arrangeOntology, TYPE_MIN } from "./model";
import { gapAt, moveStep, moveTo, orderOf, textItem } from "./reorder";
import { COLUMN_MIN, columnKey, gridColumns, minWidth } from "./tables.svelte";
import ViewTab from "./ViewTab.svelte";
import { cleanUp, emitCore, mountTest, projectShell, stubClipboard, uiSettingsOf, until } from "../../test/helpers";
import { app } from "../actions/platform.svelte";
import { uiSettings } from "../settings.svelte";
import { foreign } from "../i18n/i18n.svelte";

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

/** The user's settings of these tests, with times of their own. */
const OPEN_DELAY = 300;
beforeEach(() => {
  uiSettings.current = uiSettingsOf({ hoverOpenMs: OPEN_DELAY });
  app.info = { version: "", platform: "windows", developer: false };
});

let ws: Workspace | null = null;

afterEach(() =>
  cleanUp({
    afterUnmount: () => {
      ws?.stop();
      ws = null;
      clearAnswers();
    },
  }),
);

const XSD = "http://www.w3.org/2001/XMLSchema#";

describe("context popup beside a list", () => {
  it("datatype_side_popup", async () => {
    const asked: string[] = [];
    mockIPC((cmd, args) => {
      if (cmd !== "view_reference") return null;
      const iri = (args as { iri: string }).iri;
      asked.push(iri);
      const view: ReferenceView = {
        revision: 0,
        partial: false,
        iri,
        name: `xsd:${iri.slice(XSD.length)}`,
        shown: { text: `xsd:${iri.slice(XSD.length)}`, source: foreign(""), ambiguous: null },
        kinds: ["Datatype"],
        declared_in: null,
        editable: false,
        imported_from: null,
        deprecated: false,
        annotations: [],
        axioms: [],
        more_axioms: 0,
        usages: 3,
        namespace: XSD, paths: [],
      };
      return view;
    });
    mountTest(ValueTypeTag, {
      target: document.body,
      props: {
        value: { type: "Plain" },
        label: "",
        editable: true,
        load: async () => ({
          revision: 0,
          languages: [],
          datatypes: [
            { iri: `${XSD}string`, name: "xsd:string" },
            { iri: `${XSD}integer`, name: "xsd:integer" },
          ],
        }),
        onchange: () => undefined,
      },
    });
    document.querySelector<HTMLButtonElement>(".tag")?.click();
    await until(() => document.querySelector(".seg") !== null);
    [...document.querySelectorAll<HTMLButtonElement>(".seg button")].find((b) => b.textContent === "Datatype")?.click();
    await until(() => document.querySelectorAll("[aria-label='Value Type'] .topt").length === 2);
    const options = [...document.querySelectorAll<HTMLElement>("[aria-label='Value Type'] .topt")];
    // No tooltip with the IRI any more.
    expect(options.every((o) => !o.hasAttribute("title"))).toBe(true);
    // Resting on one shows its popup beside the list after the delay.
    options[1].dispatchEvent(new PointerEvent("pointermove", { bubbles: true, clientX: 5 }));
    await new Promise((resolve) => setTimeout(resolve, OPEN_DELAY - 100));
    expect(document.querySelector(".spop")).toBeNull();
    await until(() => document.querySelector(".spop") !== null);
    expect(document.querySelector(".spop")?.textContent).toContain(`${XSD}integer`);
    expect(document.querySelector(".spop")?.hasAttribute("data-popup")).toBe(true);
    // The keyboard on another shows its popup at once.
    options[0].dispatchEvent(new FocusEvent("focus"));
    await until(() => document.querySelector(".spop")?.textContent?.includes(`${XSD}string`) === true);
    // Leaving the list closes it.
    document.querySelector("[aria-label='Value Type'] .list")?.dispatchEvent(new PointerEvent("pointerleave"));
    await until(() => document.querySelector(".spop") === null);
    expect(asked).toEqual([`${XSD}integer`, `${XSD}string`]);
  });
});

describe("value type popup", () => {
  it("opened_by_a_click_it_takes_the_focus_and_closes_on_escape", async () => {
    mountTest(ValueTypeTag, {
      target: document.body,
      props: {
        value: { type: "Plain" },
        label: "",
        editable: true,
        load: async () => ({ revision: 0, languages: [], datatypes: [] }),
        onchange: () => undefined,
      },
    });
    const tag = document.querySelector<HTMLButtonElement>(".tag")!;
    tag.focus();
    tag.click();
    await until(() => document.querySelector("[aria-label='Value Type']") !== null);
    await until(() => document.querySelector("[aria-label='Value Type']")?.contains(document.activeElement) === true);
    document.activeElement!.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    flushSync();
    expect(document.querySelector("[aria-label='Value Type']")).toBeNull();
    expect(document.activeElement).toBe(tag);
  });
});

/** The entries of the context menu of `target` in a project window; an entry runs `act`. */
function viewMenu(target: MenuTarget, act: (action: MenuAction) => void): MenuEntry[] {
  mockIPC(() => null);
  const ws = new Workspace();
  ws.shell = projectShell();
  // The view whose menu it is.
  ws.openTab({ type: "entity", iri: "http://e/Shown" });
  const on = ws.tab(ws.active);
  if (on) ws.views.set(on.id, { foldAll: () => {} } as never);
  return targetEntries(viewMenuContext(ws, on, target, act));
}

/** The labels of `entries`, „—“ for a separator, disabled ones with their reason. */
function labels(entries: MenuEntry[]): string[] {
  return entries.map((e) =>
    e.kind === "separator" ? "—" : e.kind === "item" && e.disabled ? `(${e.label}: ${e.title ?? ""})` : e.kind === "heading" ? `# ${e.label}` : e.label,
  );
}

const info: RowInfo = { canEdit: true, canAnnotate: true, canDelete: true, canCopyTo: false, canMove: false, text: "rdfs:comment About", value: "About", canChangeType: true };

describe("context menus", () => {
  it("menu_entries", () => {
    const acts: MenuAction[] = [];
    const act = (a: MenuAction) => acts.push(a);
    const of = (target: MenuTarget) => labels(viewMenu(target, act));
    expect(of({ type: "row", key: "r", info, order: null, noun: "axiom" })).toEqual(["Edit", "Change Property…", "Add Annotation", "Change Value Type…", "—", "Copy", "Copy Value", "—", "Delete"]);
    expect(
      of({ type: "row", key: "r", info: { ...info, value: null, canEdit: false, canAnnotate: false, canDelete: false, canCopyTo: true }, order: null, noun: "axiom" }),
    ).toEqual(["(Edit: Read-Only)", "—", "Copy", "Copy to Working Ontology"]);
    expect(
      of({ type: "import", key: "i", iri: "http://e/a", doc: 2, catalog: "/p/catalog-v001.xml", web: false, cached: false, editable: true, order: null }),
    ).toEqual(["Open Ontology", "Open Resolving Catalog", "Open in Browser", "—", "Edit", "Copy Import IRI", "—", "Remove Import"]);
    expect(of({ type: "import", key: "i", iri: "http://e/a", doc: null, catalog: null, web: true, cached: true, editable: false, order: null })).toEqual([
      "(Open Ontology: Not Loaded)",
      "Open in Browser",
      "Refresh",
      "—",
      "(Edit: Read-Only)",
      "Copy Import IRI",
    ]);
    expect(of({ type: "indirect", key: "x", iri: "http://e/c", doc: 7, importDoc: 3 })).toEqual(["Open Ontology", "Show Import Paths", "—", "Copy IRI"]);
    expect(of({ type: "prefix", key: "p", name: "bfo", namespace: "http://e/bfo/", editable: true, builtIn: false, order: null })).toEqual([
      "Edit",
      "Change Name…",
      "—",
      "Copy Name",
      "Copy Namespace",
      "—",
      "Delete",
    ]);
    expect(of({ type: "prefix", key: "p", name: "xsd", namespace: "http://www.w3.org/2001/XMLSchema#", editable: true, builtIn: true, order: null })).toEqual([
      "(Edit: Built-In: Predefined by the Format)",
      "(Change Name…: Built-In: Predefined by the Format)",
      "—",
      "Copy Name",
      "Copy Namespace",
    ]);
    expect(of({ type: "iri", key: "ids", which: "ontology", value: "http://e/o", editable: true, pinned: false })).toEqual([
      "Copy",
      "Edit",
      "Pin",
      "—",
      "Open in Browser",
    ]);
    expect(of({ type: "iri", key: "ids", which: "version", value: null, editable: true, pinned: null })).toEqual([
      "(Copy: No Version IRI)",
      "Edit",
      "—",
      "(Open in Browser: No Version IRI)",
    ]);
    expect(of({ type: "iri", key: "head", which: "entity", value: "http://e/A", editable: false, pinned: true })).toEqual(["Copy", "Unpin", "—", "Open in Browser"]);
    expect(of({ type: "path", path: "C:/p/o.ttl", relative: "o.ttl", doc: 3 })).toEqual([
      "Select in Project Window",
      "Reveal in Explorer",
      "—",
      "Copy Path",
      "Copy Relative Path",
    ]);
    expect(of({ type: "catalog", path: "C:/p/catalog-v001.xml", relative: "catalog-v001.xml" })).toEqual(["Open Catalog", "Select in Project Window", "Reveal in Explorer"]);
    expect(of({ type: "title", id: "header.annotations", open: true, add: "Annotations" })).toEqual([
      "Add Annotations",
      "—",
      "Collapse",
      "Expand All",
      "Collapse All",
    ]);
    expect(of({ type: "reference", target: { type: "entity", iri: "http://e/A" }, iri: "http://e/A", name: "e:A" })).toEqual([
      "Open",
      "Open to the Right",
      "—",
      "Copy IRI",
      "Copy Short Name",
    ]);
    expect(of({ type: "pill", doc: 3, current: true })).toEqual(["Open Ontology", "(Make Working Ontology: It Is the Working Ontology)"]);
    expect(of({ type: "empty" })).toEqual(["Expand All", "Collapse All", "—", "Order of Rows", "Wide Tables"]);
    // Building menus runs nothing.
    expect(acts).toEqual([]);
  });

  it("disabled_entry_reason", () => {
    const acts: MenuAction[] = [];
    const entries = viewMenu({ type: "row", key: "r", info, order: { up: false, down: true }, noun: "axiom" }, (a) => acts.push(a));
    const up = entries.find((e) => e.kind === "item" && e.label === "Move Up");
    const down = entries.find((e) => e.kind === "item" && e.label === "Move Down");
    expect(up).toMatchObject({ disabled: true, title: "Already at the Top", shortcut: "Alt+↑" });
    expect(down).toMatchObject({ disabled: false });
    if (down?.kind === "item") down.run();
    expect(acts).toEqual([{ type: "move", key: "r", step: 1 }]);
  });
});

/** Mounts the ontology tab of mfg; returns the commands asked for (and the path revealed). */
async function mountMfg(view: OntologyView = mfgView()): Promise<string[]> {
  const asked: string[] = [];
  mockIPC(
    (cmd, args) => {
      asked.push(cmd);
      switch (cmd) {
        case "view_ontology":
          return view;
        case "reveal_in_explorer":
          asked.push((args as { path: string }).path);
          return null;
        case "undo_state":
          return { revision: view.revision, undo: null, redo: null, undo_len: 0, redo_len: 0 };
        default:
          return null;
      }
    },
    { shouldMockEvents: true },
  );
  mockWindows("main");
  const w = new Workspace();
  ws = w;
  w.listen();
  w.shell = projectShell();
  w.project = { revision: 4, root: "/p", documents: [], current: 3, name: "p", has_settings: true };
  w.current = 3;
  w.openTab({ type: "ontology", doc: 3 });
  const tab = w.tab(w.active);
  if (!tab) throw new Error("no tab");
  mountTest(ViewTab, { target: document.body, props: { ws: w, tab } });
  await until(() => document.querySelector('.tr[data-table="imports.direct"]:not(.th)') !== null);
  return asked;
}

function rightClick(element: Element | null) {
  element?.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 100, clientY: 120 }));
  flushSync();
}

/** The entries of the first level of the open menu. */
function menuLabels(): string[] {
  const menu = document.querySelector(".menu-pop");
  return [...(menu?.querySelectorAll(":scope > .mi, :scope > .msep") ?? [])].map((e) =>
    e.classList.contains("msep") ? "—" : (e.querySelector(".t")?.textContent ?? e.textContent ?? "").trim(),
  );
}

function menuItem(label: string): HTMLButtonElement | undefined {
  return [...document.querySelectorAll<HTMLButtonElement>(".menu-pop .mi")].find((b) => b.textContent?.includes(label));
}

describe("context menus in the view", () => {
  it("open_in_browser_leaves_the_app_also_for_an_iri_of_the_project", async () => {
    const asked = await mountMfg();
    rightClick(document.querySelector('.tr[data-table="imports.direct"]:not(.th) .ref'));
    menuItem("Open in Browser")?.click();
    await until(() => asked.includes("open_link") || asked.includes("follow_link"));
    expect(asked).toContain("open_link");
    expect(asked).not.toContain("follow_link");
  });

  it("context_menu_on_rows", async () => {
    const asked = await mountMfg();
    // An import row: its own menu, also on its IRI.
    rightClick(document.querySelector('.tr[data-table="imports.direct"]:not(.th) .ref'));
    expect(menuLabels()).toEqual(["Open Ontology", "Open Resolving Catalog", "Open in Browser", "—", "Edit", "Copy Import IRI", "—", "Move Up", "Move Down", "—", "Remove Import"]);
    // A press beside it closes it.
    document.querySelector(".back")?.dispatchEvent(new MouseEvent("mousedown", { bubbles: true }));
    flushSync();
    expect(document.querySelector(".menu-pop")).toBeNull();
    // An entity in a general class axiom: its own entries, then the row's.
    await until(() => document.querySelector('[data-ref$="#Spindle"]') !== null);
    rightClick(document.querySelector('[data-ref$="#Spindle"]'));
    const labels = menuLabels();
    // A class: „New Subclass…“ below it.
    expect(labels.slice(0, 7)).toEqual(["Open", "Open to the Right", "—", "New Subclass…", "—", "Copy IRI", "Copy Short Name"]);
    expect(labels).toContain("Delete");
    // Esc closes.
    document.querySelector(".menu-pop")?.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    flushSync();
    expect(document.querySelector(".menu-pop")).toBeNull();
    // The file of the ontology in its source box.
    rightClick(document.querySelector('.obox [data-menu="path"]'));
    expect(menuLabels()).toEqual(["Select in Project Window", "Reveal in Explorer", "—", "Copy Path", "Copy Relative Path"]);
    menuItem("Reveal in Explorer")?.click();
    await until(() => asked.includes("reveal_in_explorer"));
    expect(asked.at(-1)).toBe("/p/ontologies/mfg.ttl");
    // Empty room below the content.
    rightClick(document.querySelector(".editor"));
    expect(menuLabels()).toEqual(["Expand All", "Collapse All", "—", "Order of Rows", "Wide Tables"]);
  });

  it("path_menu_offers_project_entries_only_for_a_file_the_core_places_in_the_project", async () => {
    for (const [root, inside] of [["/p", true], ["/elsewhere", false]] as const) {
      document.body.innerHTML = "";
      const view = mfgView();
      view.doc = { ...view.doc, path: shownAt(view.doc.path.path, root) };
      await mountMfg(view);
      await until(() => document.querySelector('.obox [data-menu="path"]') !== null);
      rightClick(document.querySelector('.obox [data-menu="path"]'));
      expect(menuItem("Copy Relative Path")?.getAttribute("aria-disabled") === "true").toBe(!inside);
      expect(menuItem("Select in Project Window")?.getAttribute("aria-disabled") === "true").toBe(!inside);
      document.querySelector(".menu-pop")?.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
      flushSync();
    }
  });

  it("context_menu_keyboard", async () => {
    await mountMfg();
    const prefix = [...document.querySelectorAll<HTMLElement>(".cell[data-focus]")].find((c) => c.querySelector('.tr[data-table="prefixes"]'));
    expect(prefix).toBeDefined();
    prefix?.focus();
    prefix?.dispatchEvent(new KeyboardEvent("keydown", { key: "F10", shiftKey: true, bubbles: true }));
    flushSync();
    expect(menuLabels()[0]).toBe("Edit");
    // The first entry takes the focus.
    await until(() => document.activeElement?.closest(".menu-pop") !== null);
    expect(document.activeElement?.textContent).toContain("Edit");
    // The menu the key also sends as an event is no second one.
    rightClick(prefix ?? null);
    expect(document.querySelectorAll(".menu-pop").length).toBe(1);
    // Esc closes and gives the focus back to the row.
    document.activeElement?.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    flushSync();
    expect(document.querySelector(".menu-pop")).toBeNull();
    expect(document.activeElement).toBe(prefix);
  });
});

describe("column widths", () => {
  it("set_width_in_grid", () => {
    const widths = { [columnKey("prefixes", 2)]: 420, [columnKey("prefixes", 1)]: 10 };
    // A set width is fixed; one below the least width is ignored.
    expect(gridColumns("prefixes", "Scroll", widths)).toBe("16px 110px 420px 64px 48px");
    expect(minWidth("prefixes", widths)).toBe(minWidth("prefixes") - 280 + 420);
  });

  /** Drags the grip `grip` by `dx` px. */
  function drag(grip: HTMLElement, dx: number) {
    grip.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, cancelable: true, button: 0, clientX: 100, pointerId: 1 }));
    grip.dispatchEvent(new PointerEvent("pointermove", { bubbles: true, clientX: 100 + dx, pointerId: 1, buttons: 1 }));
    grip.dispatchEvent(new PointerEvent("pointerup", { bubbles: true, clientX: 100 + dx, pointerId: 1 }));
    flushSync();
  }

  it("column_resize_persists", async () => {
    await mountMfg();
    const head = document.querySelector<HTMLElement>('.tr.th[data-table="prefixes"]');
    const cell = [...(head?.querySelectorAll<HTMLElement>(".td") ?? [])].find((c) => c.textContent?.startsWith("Namespace"));
    const grip = cell?.querySelector<HTMLElement>('[role="separator"]');
    expect(grip).not.toBeNull();
    // Columns without a title (status, actions) have no grip.
    expect(head?.querySelectorAll('[role="separator"]').length).toBe(3);
    Object.defineProperty(cell, "offsetWidth", { value: 300 });
    drag(grip as HTMLElement, 60);
    expect(ws?.columns["prefixes:2"]).toBe(360);
    const rows = [...document.querySelectorAll<HTMLElement>('.tr[data-table="prefixes"]')];
    expect(rows.length).toBeGreaterThan(1);
    expect(rows.every((r) => r.style.gridTemplateColumns.includes("360px"))).toBe(true);
    // Not below the least width.
    drag(grip as HTMLElement, -1000);
    expect(ws?.columns["prefixes:2"]).toBe(COLUMN_MIN);
    // Kept in the UI state of the window.
    const part = await windowPart(ws as Workspace, null);
    if (!part) throw new Error("no part");
    expect(part.columns).toEqual({ "prefixes:2": COLUMN_MIN });
    const other = new Workspace();
    restoreLook(other, null, part);
    expect(other.columns).toEqual({ "prefixes:2": COLUMN_MIN });
  });

  it("column_reset", async () => {
    await mountMfg();
    const grip = document.querySelector<HTMLElement>('.tr.th[data-table="imports.direct"] [role="separator"]');
    drag(grip as HTMLElement, 40);
    expect(Object.keys(ws?.columns ?? {})).toEqual(["imports.direct:1"]);
    grip?.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
    flushSync();
    expect(ws?.columns).toEqual({});
  });

  it("annotation_columns_resize_from_the_header", async () => {
    await mountMfg();
    const head = document.querySelector<HTMLElement>('[aria-label="Annotation Columns"]');
    const grip = head?.querySelector<HTMLElement>('[aria-label="Resize Property"]');
    expect(grip).not.toBeNull();
    Object.defineProperty(grip?.parentElement, "offsetWidth", { value: 200 });
    drag(grip as HTMLElement, 35);
    expect(ws?.columns[PROPERTY_COLUMN]).toBe(235);
    grip?.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
    flushSync();
    expect(ws?.columns[PROPERTY_COLUMN]).toBeUndefined();
  });

  it("value_type_min_width", () => {
    // One character and „…“ in the pill.
    expect(TYPE_MIN).toBe(Math.ceil(2 * 6.6) + 12);
    // The value type column follows the set width; the property column narrows by the indent per level.
    expect(annotationColumns({ [TYPE_COLUMN]: 30, [PROPERTY_COLUMN]: 150 }, 64)).toEqual({
      "--prop-col": "150px",
      "--prop-col-1": "126px",
      "--prop-col-2": "102px",
      "--prop-col-3": "78px",
      "--type-w": "30px",
    });
    // A group without annotations has no value type column.
    expect(annotationColumns({ [TYPE_COLUMN]: 30 }, null)).toEqual({});
  });
});

describe("reordering in the text", () => {
  const group = (format = "Turtle") => {
    const view = mfgView();
    const more = ["a", "b", "c"].map((name) => ({ name, namespace: `http://example.org/${name}#`, usages: 0, built_in: false }));
    const arranged = arrangeOntology({ ...view, format, prefixes: [...view.prefixes, ...more] });
    const g = arranged.sections.flatMap((s) => s.groups).find((g) => g.id === "prefixes");
    if (!g) throw new Error("no prefixes");
    return g;
  };

  it("drag_reorders", () => {
    const g = group();
    const n = g.entries.length;
    expect(n).toBeGreaterThan(2);
    // The gap a pointer is in: before the row whose middle lies below it.
    const rows = [
      { top: 0, bottom: 20 },
      { top: 20, bottom: 40 },
      { top: 40, bottom: 60 },
    ];
    expect(gapAt(rows, 5)).toBe(0);
    expect(gapAt(rows, 15)).toBe(1);
    expect(gapAt(rows, 55)).toBe(3);
    // The first row dropped below the third goes before the fourth; dropped in its own gaps it stays.
    const name = (i: number) => (g.entries[i].type === "prefix" ? (g.entries[i] as { prefix: { name: string } }).prefix.name : "");
    expect(moveTo(g, 0, 3)).toEqual({ item: { type: "Prefix", name: name(0) }, before: n > 3 ? { type: "Prefix", name: name(3) } : null });
    expect(moveTo(g, 0, 0)).toBeNull();
    expect(moveTo(g, 0, 1)).toBeNull();
    // To the end: before nothing.
    expect(moveTo(g, 0, n)?.before).toBeNull();
    // A step: up before the one above, down before the one after the next.
    expect(moveStep(g, 1, -1)).toEqual({ item: { type: "Prefix", name: name(1) }, before: { type: "Prefix", name: name(0) } });
    expect(moveStep(g, 0, -1)).toBeNull();
    expect(orderOf(g, 0, true, true)).toEqual({ up: false, down: true });
    expect(orderOf(g, n - 1, true, true)).toEqual({ up: true, down: false });
    expect(orderOf(g, 0, true, false)).toBeNull();
  });

  it("no_drag_other_formats", () => {
    const g = group("Manchester Syntax");
    const order = orderOf(g, 1, false, true);
    expect(order).toBeNull();
    // The menu has no entries for it.
    const entries = viewMenu({ type: "prefix", key: "p", name: "x", namespace: "http://x#", editable: true, builtIn: false, order }, () => {});
    expect(entries.flatMap((e) => (e.kind === "item" ? [e.label] : [])).filter((label) => label.startsWith("Move"))).toEqual([]);
    // Other groups and built-in prefixes do not move.
    expect(orderOf({ ...g, id: "imports.indirect" }, 0, true, true)).toBeNull();
    expect(textItem({ type: "prefix", prefix: { name: "xsd", namespace: "x", usages: 0, built_in: true } })).toBeNull();
  });

  it("grips_follow_the_cores_answer_not_the_name_of_the_format", async () => {
    const more = ["a", "b"].map((name) => ({ name, namespace: `http://example.org/${name}#`, usages: 0, built_in: false }));
    const grips = () =>
      [...document.querySelectorAll<HTMLElement>(".cell")].filter((c) => c.querySelector('.tr[data-table="prefixes"]') && c.querySelector(".rgrip")).length;
    for (const [format, reorder, moves] of [
      ["Functional Syntax", true, true],
      ["Turtle", false, false],
    ] as const) {
      document.body.innerHTML = "";
      const view = mfgView();
      await mountMfg({ ...view, format, reorder, prefixes: [...view.prefixes, ...more] });
      await until(() => document.querySelector('.tr[data-table="prefixes"]') !== null);
      expect(grips() > 0).toBe(moves);
    }
  });

  it("an_import_that_cannot_move_has_no_grip", async () => {
    await mountMfg({ ...mfgView(), reorder: false });
    const direct = document.querySelector('.tr[data-table="imports.direct"]:not(.th)')!;
    expect(direct.closest(".cell")?.querySelector(".rgrip")).toBeNull();
  });

  it("the_import_grip_has_its_own_space_beside_the_status", async () => {
    const view = mfgView();
    const imp = view.imports[0];
    view.imports.push({ ...imp, iri: "http://example.org/other", row: { ...imp.row, id: { doc: 3, key: 709 } } });
    await mountMfg(view);
    const direct = document.querySelector<HTMLElement>('.tr[data-table="imports.direct"]:not(.th)')!;
    expect(direct.querySelector(".mk .rgrip + .ok")).not.toBeNull();
    expect(direct.style.gridTemplateColumns).toMatch(/^34px /);
  });

  it("an_import_with_nowhere_to_go_has_no_grip", async () => {
    // Alone, or in an ontology that cannot change.
    await mountMfg();
    const rows = (table: string) => [...document.querySelectorAll<HTMLElement>(`.tr[data-table="${table}"]:not(.th)`)];
    expect(rows("imports.direct")).toHaveLength(1);
    expect(document.querySelector(".mk .rgrip")).toBeNull();
    document.body.innerHTML = "";
    const view = mfgView();
    view.imports.push({ ...view.imports[0], iri: "http://example.org/other", row: { ...view.imports[0].row, id: { doc: 3, key: 709 } } });
    view.documents.find((d) => d.id === 3)!.editable = false;
    await mountMfg(view);
    expect(rows("imports.direct")).toHaveLength(2);
    expect(document.querySelector(".mk .rgrip")).toBeNull();
  });

  it("an_indirect_import_has_no_grip_beside_ones_that_move", async () => {
    const view = mfgView();
    view.imports.push({ ...view.imports[0], iri: "http://example.org/other", row: { ...view.imports[0].row, id: { doc: 3, key: 709 } } });
    await mountMfg(view);
    await until(() => document.querySelector('.tr[data-table="imports.indirect"]:not(.th)') !== null);
    expect(document.querySelectorAll('.tr[data-table="imports.direct"]:not(.th) .rgrip')).toHaveLength(2);
    expect(document.querySelector('.tr[data-table="imports.indirect"]:not(.th)')!.closest(".cell")!.querySelector(".rgrip")).toBeNull();
  });

  /** The ontology with two rows in each group whose rows move. */
  function pairs(): OntologyView {
    const view = mfgView();
    const again = (r: Row, key: number): Row => ({ ...r, id: { doc: 3, key } });
    const [imp] = view.imports;
    view.imports.push({ ...imp, iri: "http://example.org/other", row: again(imp.row, 709) });
    view.header.annotations.push(again(view.header.annotations[0], 710));
    view.general_class_axioms = [view.general_class_axioms[0], again(view.general_class_axioms[0], 711)];
    view.general_class_axiom_ids = view.general_class_axioms.map((r) => r.id);
    return view;
  }

  it.each([
    ["as_in_the_document", true, true],
    ["in_the_order_of_the_user", false, true],
    ["read_only", true, false],
  ])("rows_move_only_in_the_order_of_the_document: %s", async (_name, reorder, editable) => {
    const view = { ...pairs(), reorder };
    view.documents.find((d) => d.id === 3)!.editable = editable;
    const asked = await mountMfg(view);
    await until(() => document.querySelector('[data-focus="r:3:711"]') !== null);
    const moves = reorder && editable;
    const last = view.prefixes.filter((p) => !p.built_in).at(-1)!;
    const rows = ["r:3:710", "r:3:711", `p:${last.name}`, document.querySelectorAll('.tr[data-table="imports.direct"]:not(.th)')[1].closest<HTMLElement>("[data-focus]")!.dataset.focus!];
    let sent = 0;
    for (const at of rows) {
      const cell = document.querySelector<HTMLElement>(`[data-focus="${at}"]`)!;
      expect(cell.querySelector(".rgrip") !== null, at).toBe(moves);
      rightClick(cell);
      expect(menuLabels().includes("Move Up"), at).toBe(moves);
      document.querySelector(".back")?.dispatchEvent(new MouseEvent("mousedown", { bubbles: true }));
      flushSync();
      cell.focus();
      cell.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowUp", altKey: true, bubbles: true }));
      await sleep(5);
      if (moves) sent++;
      expect(asked.filter((cmd) => cmd === "move_in_text"), at).toHaveLength(sent);
    }
    expect(ws!.notifications.list).toEqual([]);
  });

  it.each([
    ["alone", false],
    ["while_the_order_changes", true],
  ])("switching_the_order_while_dragging_moves_nothing: %s", async (_name, switched) => {
    const view = pairs();
    const asked = await mountMfg(view);
    const first = `r:3:${view.header.annotations[0].id.key}`;
    const at = (type: string, clientY: number, buttons: number) => new PointerEvent(type, { bubbles: true, cancelable: true, button: 0, buttons, pointerId: 1, clientX: 0, clientY });
    // Every row is at 0, 0 here: a release there is below the last one.
    document.querySelector<HTMLElement>(`[data-focus="${first}"] .rgrip`)!.dispatchEvent(at("pointerdown", 20, 1));
    window.dispatchEvent(at("pointermove", 0, 1));
    expect(dragging.active).toBe(true);
    if (switched) {
      await emitCore("OrderChanged", { revision: 4 });
      expect(dragging.active).toBe(false);
    }
    window.dispatchEvent(at("pointerup", 0, 0));
    await sleep(20);
    expect(asked.includes("move_in_text")).toBe(!switched);
  });

  it("move_keyboard_sends_move", async () => {
    const view = mfgView();
    const moved: unknown[] = [];
    mockIPC(
      (cmd, args) => {
        switch (cmd) {
          case "view_ontology":
            return view;
          case "move_in_text":
            moved.push(args);
            return { revision: view.revision, created: [], renamed: [] };
          case "undo_state":
            return { revision: view.revision, undo: null, redo: null, undo_len: 0, redo_len: 0 };
          default:
            return null;
        }
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    const w = new Workspace();
    ws = w;
    w.listen();
    w.project = { revision: 4, root: "/p", documents: [], current: 3, name: "p", has_settings: true };
    w.current = 3;
    w.openTab({ type: "ontology", doc: 3 });
    const tab = w.tab(w.active);
    if (!tab) throw new Error("no tab");
    mountTest(ViewTab, { target: document.body, props: { ws: w, tab } });
    await until(() => document.querySelector('.tr[data-table="prefixes"]') !== null);
    const cells = [...document.querySelectorAll<HTMLElement>(".cell[data-focus]")].filter((c) => c.querySelector('.tr[data-table="prefixes"]'));
    const second = cells[1];
    expect(second.querySelector(".rgrip")).not.toBeNull();
    second.focus();
    second.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowUp", altKey: true, bubbles: true }));
    await until(() => moved.length === 1);
    const names = view.prefixes.map((p) => p.name);
    expect(moved[0]).toMatchObject({ doc: 3, item: { type: "Prefix", name: names[1] }, before: { type: "Prefix", name: names[0] } });
  });
});

describe("the source box of an ontology", () => {
  it("origin_relative_path_and_copy", async () => {
    mountTest(OriginLine, {
      target: document.body,
      props: { origin: { text: "Resolved via Catalog", catalog: shownAt("/p/catalog-v001.xml", "/p"), file: shownAt("/p/imports/bfo.owl", "/p"), reason: null } },
    });
    flushSync();
    const file = document.querySelector<HTMLElement>('[data-menu="path"]');
    // Inside the project: relative; the menu and Ctrl+click keep the full path.
    expect(file?.textContent).toBe("imports/bfo.owl");
    expect(file?.dataset.path).toBe("/p/imports/bfo.owl");
    // The catalog's name in monospace.
    expect(document.querySelector('[data-menu="catalog"]')?.classList.contains("mono")).toBe(true);
    // Copy Path copies the full path.
    const copied = stubClipboard();
    document.querySelector<HTMLButtonElement>('[aria-label="Copy Path"]')?.click();
    await until(() => copied.length > 0);
    expect(copied).toEqual(["/p/imports/bfo.owl"]);
    // Outside the project: as it is.
    document.body.innerHTML = "";
    mountTest(OriginLine, {
      target: document.body,
      props: { origin: { text: "Local File, Given as file: IRI", catalog: null, file: shownAt("/elsewhere/x.owl"), reason: null } },
    });
    flushSync();
    expect(document.querySelector('[data-menu="path"]')?.textContent).toBe("/elsewhere/x.owl");
  });
});
