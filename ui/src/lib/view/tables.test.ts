import { worded } from "../i18n/i18n.svelte";
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { flushSync } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import type { EntityView, WideTables } from "../api/bindings";
import { machineView, mfgView } from "../fixtures";
import { Workspace } from "../shell/workspace.svelte";
import { GAP, GUARD, LEAD, RAIL, TABLES, TableScroll, gridColumns, maxOffset, minWidth, sideways, tableBars, widest } from "./tables.svelte";
import ViewTab from "./ViewTab.svelte";
import { cleanUp, mountTest, uiSettingsOf, until } from "../../test/helpers";
import { uiSettings } from "../settings.svelte";
import { copyIri, copyToCurrent } from "../actions/row";

const MACHINE = "https://w3id.org/acme/mfg#Machine";

let ws: Workspace | null = null;

afterEach(() => cleanUp({ afterUnmount: () => {
  ws?.stop();
  ws = null;
} }));

/** The entity tab of Machine with its usages open, in `mode`. */
async function machine(mode: WideTables = "Scroll", view = machineView()): Promise<Workspace> {
  mockIPC(
    (cmd) => {
      switch (cmd) {
        case "view_entity":
          return view;
        case "undo_state":
          return { revision: 4, undo: null, redo: null, undo_len: 0, redo_len: 0 };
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
  uiSettings.current = uiSettingsOf({ wideTables: mode });
  w.openTab({ type: "entity", iri: MACHINE });
  const tab = w.tab(w.active);
  if (!tab) throw new Error("no tab");
  tab.folding.collapsed.delete("usages");
  mountTest(ViewTab, { target: document.body, props: { ws: w, tab } });
  await until(() => document.querySelector('[data-row="r:3:140"]') !== null);
  return w;
}

/** The rows of the usages table, its header row first. */
function usageRows(): HTMLElement[] {
  return [...document.querySelectorAll<HTMLElement>('.tr[data-table="usages"]')];
}

/** What the first drawing in `html` draws. */
function drawn(html: string): string | null | undefined {
  return new DOMParser().parseFromString(html, "text/html").querySelector("path")?.getAttribute("d");
}

describe("tables", () => {
  it("a_copy_into_the_working_ontology_has_one_sign_that_is_not_that_of_a_copy_to_the_clipboard", async () => {
    await machine("Scroll", JSON.parse(JSON.stringify(machineView()).replaceAll('"editable":true', '"editable":false')) as EntityView);
    const signs = new Set<string | null | undefined>();
    const buttons = { row: 0, tr: 0 };
    for (const row of document.querySelectorAll<HTMLElement>('[data-row^="r:3:"]')) {
      row.dispatchEvent(new PointerEvent("pointerenter"));
      row.dispatchEvent(new MouseEvent("mouseenter"));
      flushSync();
      const button = row.querySelector('[aria-label="Copy to Working Ontology"]');
      if (!button) continue;
      signs.add(drawn(button.innerHTML));
      buttons[row.matches("[data-table]") || row.querySelector("[data-table]") || row.closest("[data-table]") ? "tr" : "row"]++;
    }
    // Rows of a list and of the table of usages.
    expect(Math.min(buttons.row, buttons.tr)).toBeGreaterThan(0);
    expect(signs.size).toBe(1);
    expect(signs).not.toContain(drawn(String(copyIri.icon)));
    expect(signs).toContain(drawn(String(copyToCurrent.icon)));
  });

  it("kap9_table_columns_and_min_width", () => {
    expect(TABLES.usages.map((c) => c.title && worded(c.title))).toEqual([null, "Axiom", "Ontology", null]);
    expect(TABLES["imports.direct"].map((c) => c.title && worded(c.title))).toEqual([null, "Ontology", "Source", "Resolved From", "Referenced", null]);
    expect(TABLES["imports.indirect"].map((c) => c.title && worded(c.title))).toEqual([null, "Ontology", "Imported Via", "Resolved From", "Referenced", null]);
    expect(TABLES.prefixes.map((c) => c.title && worded(c.title))).toEqual([null, "Prefix", "Namespace", "Usages", null]);
    // The least width: the columns' least widths, the gaps between them, the room at both ends.
    const columns = TABLES.usages;
    expect(minWidth("usages")).toBe(LEAD + GUARD + columns.reduce((n, c) => n + c.min, 0) + GAP * (columns.length - 1));
    expect(minWidth("gca")).toBe(0);
    expect(widest(["usages", "prefixes", "imports.direct"])).toBe(minWidth("imports.direct"));
    // Fixed columns stay; shared ones have their least width, except when cells wrap.
    expect(gridColumns("usages", "Scroll")).toBe("16px minmax(320px, 1fr) 96px 92px");
    expect(gridColumns("usages", "Wrap")).toBe("16px minmax(120px, 1fr) 96px 92px");
    expect(minWidth("usages", {}, "Wrap")).toBe(minWidth("usages") - 200);
    // A column that needs less than that keeps its own least width.
    expect(minWidth("prefixes", {}, "Wrap")).toBe(minWidth("prefixes") - 160);
    // Numbers are right-aligned.
    expect(TABLES.prefixes.find((c) => c.title?.id === "column-usages")?.num).toBe(true);
  });

  it("kap9_table_scroll_shared_per_table", async () => {
    // One offset per table, in bounds of the rows' width.
    const scroll = new TableScroll();
    scroll.width = 400;
    expect(scroll.by("usages", 100)).toBe(true);
    expect(scroll.of("usages")).toBe(100);
    expect(scroll.of("prefixes")).toBe(0);
    scroll.by("usages", 10_000);
    expect(scroll.of("usages")).toBe(maxOffset("usages", 400));
    expect(scroll.by("usages", 1)).toBe(false);
    // Wider rows than the table: nothing to scroll, the offset falls back.
    scroll.width = 2000;
    expect(scroll.of("usages")).toBe(0);
    // Shift turns the wheel sideways; a touchpad swipe is sideways itself; up and down stays the list's.
    expect(sideways({ x: 0, y: 40 }, true)).toBe(40);
    expect(sideways({ x: 30, y: 2 }, false)).toBe(30);
    expect(sideways({ x: 0, y: 40 }, false)).toBe(0);

    // In the view: Shift+wheel over one row moves every row of its table, the header row too.
    await machine();
    const rows = usageRows();
    expect(rows.length).toBe(4);
    expect(rows[0].classList.contains("th")).toBe(true);
    const clip = rows[2].parentElement;
    if (!clip) throw new Error("no clip");
    const wheel = new WheelEvent("wheel", { deltaY: 120, shiftKey: true, cancelable: true, bubbles: true });
    clip.dispatchEvent(wheel);
    flushSync();
    expect(wheel.defaultPrevented).toBe(true);
    for (const row of usageRows()) expect(row.style.transform).toBe("translateX(-120px)");
    for (const row of usageRows()) expect(row.style.minWidth).toBe(`${minWidth("usages")}px`);
  });

  it("shift_wheel_in_lines_or_pages_moves_a_table_by_lines_or_its_width", async () => {
    await machine();
    const clip = usageRows()[2].parentElement;
    if (!clip) throw new Error("no clip");
    clip.style.lineHeight = "20px";
    Object.defineProperty(clip, "clientWidth", { configurable: true, value: 50 });
    clip.dispatchEvent(new WheelEvent("wheel", { deltaY: 3, deltaMode: WheelEvent.DOM_DELTA_LINE, shiftKey: true, cancelable: true, bubbles: true }));
    flushSync();
    for (const row of usageRows()) expect(row.style.transform).toBe("translateX(-60px)");
    clip.dispatchEvent(new WheelEvent("wheel", { deltaY: 1, deltaMode: WheelEvent.DOM_DELTA_PAGE, shiftKey: true, cancelable: true, bubbles: true }));
    flushSync();
    for (const row of usageRows()) expect(row.style.transform).toBe("translateX(-110px)");
  });

  it("kap9_table_bar_spans_its_table", () => {
    const scroll = new TableScroll();
    scroll.width = 400;
    // A table from 100 to 900 px of the content: its bar spans it, whatever the scroll position.
    const [bar] = tableBars([{ id: "usages", top: 100, bottom: 900 }], scroll);
    expect([bar.top, bar.height]).toEqual([100, 800]);
    expect(bar.from).toBe(0);
    expect(bar.track).toBe(400 - RAIL);
    // Not wider than the rows: no bar.
    scroll.width = 2000;
    expect(tableBars([{ id: "usages", top: 0, bottom: 300 }], scroll)).toEqual([]);
  });

  it("kap9_table_wrap_grows_rows", async () => {
    await machine("Wrap");
    for (const row of usageRows()) {
      expect(row.classList.contains("wrap")).toBe(true);
      // The rows take the view's width, their cells wrap and the list measures their height; each column stays wide
      // enough for a word.
      expect(row.style.minWidth).toBe(`${minWidth("usages", {}, "Wrap")}px`);
      expect(row.style.gridTemplateColumns).toContain("minmax(120px, 1fr)");
    }
    // A narrower view scrolls the table sideways, as in „Scroll Each Table“.
    const clip = usageRows()[1].parentElement;
    const wheel = new WheelEvent("wheel", { deltaY: 120, shiftKey: true, cancelable: true, bubbles: true });
    clip?.dispatchEvent(wheel);
    flushSync();
    expect(wheel.defaultPrevented).toBe(true);
    for (const row of usageRows()) expect(row.style.transform).toBe("translateX(-120px)");
  });

  it("a_wrapped_table_scrolls_only_as_far_as_its_least_width", () => {
    let mode: WideTables = "Wrap";
    const scroll = new TableScroll(() => ({}), () => mode);
    scroll.width = minWidth("usages", {}, "Wrap") - 50;
    scroll.by("usages", 10_000);
    expect(scroll.of("usages")).toBe(50);
    expect(tableBars([{ id: "usages", top: 0, bottom: 300 }], scroll)).toHaveLength(1);
    scroll.width += 50;
    expect(tableBars([{ id: "usages", top: 0, bottom: 300 }], scroll)).toEqual([]);
    mode = "Scroll";
    expect(tableBars([{ id: "usages", top: 0, bottom: 300 }], scroll)).toHaveLength(1);
  });

  it("kap9_table_scroll_whole_view_keeps_bars", async () => {
    await machine("Whole");
    const viewport = document.querySelector<HTMLElement>(".viewport");
    expect(viewport?.classList.contains("wide")).toBe(true);
    expect(document.querySelector<HTMLElement>(".spacer")?.style.minWidth).toBe(`${minWidth("usages")}px`);
    // The toolbar lies over the list, not in it: it does not scroll sideways with it.
    const tools = document.querySelector(".vtools");
    expect(tools).not.toBeNull();
    expect(viewport?.contains(tools)).toBe(false);
    // No table moves on its own.
    for (const row of usageRows()) expect(row.style.transform).toBe("");
    // Back to Scroll Each Table: the list is as wide as the view again.
    uiSettings.current = uiSettingsOf({ wideTables: "Scroll" });
    flushSync();
    expect(document.querySelector(".viewport")?.classList.contains("wide")).toBe(false);
  });

  it("kap9_imports_and_prefixes_as_tables", async () => {
    mockIPC(
      (cmd, args) => {
        switch (cmd) {
          case "view_ontology":
            return mfgView();
          case "read_file":
            return { path: (args as { path: string }).path, text: "<catalog/>", hash: "h" };
          case "file_target":
            // As the core: the catalog is no document, a text tab by its path in the project.
            return { type: "Text", path: (args as { path: string }).path.replace(/^\/p\//, "") };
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
    w.openTab({ type: "ontology", doc: 3 });
    const tab = w.tab(w.active);
    if (!tab) throw new Error("no tab");
    mountTest(ViewTab, { target: document.body, props: { ws: w, tab } });
    await until(() => document.querySelector('.tr[data-table="imports.direct"]:not(.th)') !== null);
    const cells = (table: string) =>
      [...document.querySelectorAll<HTMLElement>(`.tr[data-table="${table}"]:not(.th)`)].map((r) =>
        [...r.children].map((c) => c.textContent?.trim() ?? ""),
      );
    // Status, ontology with its title, source, resolved from, referenced (no axioms).
    const [bfo] = cells("imports.direct");
    expect(bfo.slice(1, 5)).toEqual(["http://purl.obolibrary.org/obo/bfo/2020/bfo.owlBFO 2020", "Catalog", "imports/bfo-2020.owl", "9"]);
    expect(document.querySelector('.tr[data-table="imports.direct"] [aria-label="Loaded"]')).not.toBeNull();
    // Indirect: the imports on the way, another path, a cycle; unknown figures as a dash.
    const indirect = cells("imports.indirect");
    expect(indirect[0][2]).toBe("via b+1");
    expect(indirect[1][2]).toContain("Cycle");
    expect(indirect[1][4]).toBe("—");
    // Prefixes: usages, no note.
    expect(cells("prefixes").map((r) => [r[1], r[3]])).toEqual([
      [":", "47"],
      ["bfo:", "4"],
    ]);
    // No „Edit Catalog“ any more; the pill „Catalog“ opens the catalog that resolved the import.
    expect([...document.querySelectorAll("button")].some((b) => b.textContent === "Edit Catalog")).toBe(false);
    const pill = document.querySelector<HTMLButtonElement>('.tr[data-table="imports.direct"] button.chip.link');
    expect(pill?.textContent).toBe("Catalog");
    pill?.click();
    await until(() => w.tab(w.active)?.target.type === "file");
    expect(w.tab(w.active)?.target.type).toBe("file");
  });

  it("a_usage_goes_to_its_entity_with_a_button", async () => {
    const w = await machine();
    const button = document.querySelector<HTMLButtonElement>('[data-row="r:3:140"] .end .go');
    expect(button?.title).toContain("CNCMachine");
    button?.click();
    expect(w.tab(w.active)?.target).toEqual({ type: "entity", iri: "https://w3id.org/acme/mfg#CNCMachine" });
    document.querySelector<HTMLButtonElement>('[data-row="r:3:141"] .end .go')?.click();
    expect(w.tab(w.active)?.target).toEqual({ type: "ontology", doc: 3 });
  });

  it("a_usage_of_several_entities_lets_choose", async () => {
    const view = machineView();
    const rows = view.sections[2].groups[0].rows;
    rows[1].owners.push(...rows[0].owners);
    const w = await machine("Scroll", view);
    const button = document.querySelector<HTMLButtonElement>('[data-row="r:3:140"] .end .go')!;
    button.click();
    await until(() => !!document.querySelector('[role="menu"]'));
    const entries = [...document.querySelectorAll<HTMLButtonElement>('[role="menuitem"]')];
    expect(entries).toHaveLength(2);
    expect(entries[1].textContent).toContain("bfo:BFO_0000040");
    entries[1].click();
    expect(w.tab(w.active)?.target).toMatchObject({ type: "entity", iri: expect.stringContaining("BFO_0000040") });
  });
});
