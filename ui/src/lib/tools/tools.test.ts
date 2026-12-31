import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { createRawSnippet, flushSync, mount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { EntityNode } from "../api/bindings";
import { Workspace } from "../shell/workspace.svelte";
import EntitiesTool from "./EntitiesTool.svelte";
import { ToolLayout } from "./layout.svelte";
import { ListGoals } from "./windowed.svelte";
import ProjectTool from "./ProjectTool.svelte";
import ToolArea from "./ToolArea.svelte";
import ToolWindow from "./ToolWindow.svelte";
import { uiSettings } from "../settings.svelte";
import { cleanUp, emitCore, mountTest, noticeText, pressAt, uiSettingsOf, unmountTest, until, windowKeys } from "../../test/helpers";
import { foreign, msg } from "../i18n/i18n.svelte";
import ToolsInArea from "../../test/ToolsInArea.svelte";

let component: ReturnType<typeof mount> | null = null;

afterEach(() => cleanUp());

function entity(name: string, imported = false, children = 0): EntityNode {
  return { iri: `http://e/${name}`, name, shown: { text: name, source: msg("name-from-fragment"), ambiguous: null }, kind: "Class", imported, origin: imported ? "Outside" : "Current", children };
}

/** The core of a small project: two classes under owl:Thing, one imported; Machine has CNC below. */
function mockEntities() {
  mockIPC((cmd, args) => {
    const a = args as Record<string, unknown>;
    switch (cmd) {
      case "entity_kinds":
        return { revision: 1, kinds: [{ kind: "Class", count: 3 }, { kind: "Datatype", count: 0 }] };
      case "entity_children":
        if (a.parent === null) return { revision: 1, total: 1, offset: 0, nodes: [{ ...entity("owl:Thing", false, 2), iri: "owl:Thing" }] };
        if (a.parent === "owl:Thing") return { revision: 1, total: 2, offset: 0, nodes: [entity("Machine", false, 1), entity("Process", true)] };
        return { revision: 1, total: 1, offset: 0, nodes: [entity("CNC")] };
      default:
        return null;
    }
  });
  mockWindows("main");
}

/** The text of `element` without white space. */
function text(element: Element | null | undefined): string {
  return (element?.textContent ?? "").replace(/\s+/g, "");
}

function rows(): string[] {
  return [...document.querySelectorAll('[data-tool="entities"] [role="treeitem"]')].map(text);
}

function mountEntities(layout = new ToolLayout()): { ws: Workspace; layout: ToolLayout } {
  const ws = new Workspace();
  component = mountTest(EntitiesTool, { target: document.body, props: { ws, layout } });
  flushSync();
  return { ws, layout };
}

function key(target: Element, k: string) {
  target.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true }));
}

describe("tool windows", () => {
  it("filter_chip_shows_while_the_taxonomy_is_filtered_and_clears_it", async () => {
    mockEntities();
    const { ws } = mountEntities();
    expect(document.querySelector(".fchip")).toBeNull();
    ws.toolScopes.entities = { mode: "Current", chosen: [] };
    flushSync();
    const chip = document.querySelector(".fchip");
    expect(chip?.textContent).toContain("Working Ontology");
    // In the line below the head, which has the search field too; not in the head.
    expect(chip?.closest(".findbar")).not.toBeNull();
    expect(chip?.closest(".pane-h")).toBeNull();
    // A click on the chip leads back to the filter options.
    document.querySelector<HTMLButtonElement>(".fchip .fmain")?.click();
    flushSync();
    const options = [...document.querySelectorAll(".menu-pop .mi")].map((e) => e.textContent?.trim());
    expect(options).toContain("●Working Ontology Only");
    expect(options).toContain("Choose Ontologies…");
    document.querySelector<HTMLButtonElement>('.fchip [aria-label="Show Everything"]')?.click();
    flushSync();
    expect(document.querySelector(".fchip")).toBeNull();
    expect(ws.treeScope("entities").mode).toBe("All");
  });

  it("other_rules_for_names_bring_the_tree_anew", async () => {
    let name = "Machine";
    mockIPC(
      (cmd, args) => {
        if (cmd === "entity_kinds") return { revision: 1, kinds: [{ kind: "Class", count: 1 }] };
        if (cmd === "entity_children") return { revision: 1, total: 1, offset: 0, nodes: [(args as { parent: string | null }).parent === null ? { ...entity(name), iri: "http://e/Machine" } : entity("x")] };
        return null;
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    const { ws } = mountEntities();
    ws.listen();
    await until(() => rows().length === 1);
    document.querySelector<HTMLButtonElement>('[data-tool="entities"] .tchev')?.click();
    await until(() => rows().some((r) => r.includes("Machine")));
    name = "machine tool";
    await emitCore("NamesChanged", { revision: 1 });
    await until(() => rows().some((r) => r.includes("machinetool")));
  });

  it("menu_has_modes_slots_hide", async () => {
    mockEntities();
    const { layout } = mountEntities();
    const options = document.querySelector<HTMLButtonElement>('[aria-label="Entities Options"]');
    options?.click();
    flushSync();
    const all = () => [...document.querySelectorAll<HTMLElement>(".menu-pop .mi, .menu-pop .mlab")];
    const items = all().map((e) => e.textContent?.trim());
    expect(items).toEqual([
      "Filter Entities by Ontology",
      "●Show Everything",
      "Import Closure of Working Ontology",
      "Working Ontology Only",
      "Choose Ontologies…",
      "View Mode",
      "Move To",
      "HideShift+Esc",
    ]);
    const below = (name: string) => {
      const had = items.length;
      all().find((e) => e.textContent?.trim() === name)?.click();
      flushSync();
      return all().slice(had);
    };
    expect(below("View Mode").map((e) => e.textContent?.trim())).toEqual(["●Dock Pinned", "Dock Unpinned", "Undock", "Float", "Window"]);
    // Each place has a sign that shows where it is, and the check mark after its name.
    const places = below("Move To");
    expect(places.map((e) => e.textContent?.trim())).toEqual(["Left Top●", "Left Bottom", "Right Top", "Right Bottom", "Bottom Left", "Bottom Right"]);
    expect(new Set(places.map((e) => e.querySelector("svg")?.innerHTML)).size).toBe(6);
    [...document.querySelectorAll<HTMLButtonElement>(".menu-pop .mi")].find((b) => b.textContent?.includes("Right Bottom"))?.click();
    expect(layout.tools.entities).toEqual({ slot: "rb", mode: "pinned", visible: true });
  });

  it("tool_window_skeleton_until_index", async () => {
    let answer = null as ((kinds: unknown) => void) | null;
    mockIPC((cmd) => (cmd === "entity_kinds" ? new Promise((resolve) => (answer = resolve)) : null));
    mockWindows("main");
    mountEntities();
    // The index is built: skeleton rows stand where the kinds will be.
    expect(document.querySelector('[data-tool="entities"] .skeleton')).not.toBeNull();
    await until(() => answer !== null);
    answer?.({ revision: 1, kinds: [{ kind: "Class", count: 0 }] });
    await until(() => rows().length === 1);
    expect(document.querySelector('[data-tool="entities"] .skeleton')).toBeNull();
  });

  it("minus_and_shift_esc_hide", () => {
    mockEntities();
    const { layout } = mountEntities();
    document.querySelector<HTMLButtonElement>('[aria-label="Hide Entities"]')?.click();
    expect(layout.tools.entities.visible).toBe(false);
    layout.show("entities");
    const section = document.querySelector('[data-tool="entities"]') as HTMLElement;
    section.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", shiftKey: true, bubbles: true }));
    expect(layout.tools.entities.visible).toBe(false);
  });

  it("a_tool_window_that_goes_as_the_focus_leaves_it_ends_without_an_error", () => {
    vi.useFakeTimers();
    try {
      vi.spyOn(document, "hasFocus").mockReturnValue(true);
      const layout = new ToolLayout();
      layout.setMode("entities", "unpinned");
      mountTest(ToolsInArea, { target: document.body, props: { layout } });
      flushSync();
      const tool = document.querySelector<HTMLElement>('[data-tool="entities"]')!;
      const left = vi.spyOn(layout, "focusLeft");
      tool.dispatchEvent(new FocusEvent("focusout", { bubbles: true }));
      layout.hide("entities");
      flushSync();
      expect(document.querySelector('[data-tool="entities"]')).toBeNull();
      vi.runAllTimers();
      expect(left.mock.calls).toEqual([["entities"]]);
      expect(layout.tools.entities.visible).toBe(false);
    } finally {
      vi.useRealTimers();
    }
  });

  it("stripe_button_hides_a_shown_tool_window", async () => {
    const layout = new ToolLayout();
    component = mountTest(ToolArea, {
      target: document.body,
      props: {
        layout,
        editor: createRawSnippet(() => ({ render: () => "<main></main>" })),
        tool: createRawSnippet((id: () => string) => ({ render: () => `<section data-tool="${id()}" tabindex="-1"></section>` })),
      },
    });
    flushSync();
    const button = document.querySelector<HTMLButtonElement>('[aria-label="Entities (Alt+1)"]');
    // Shown without the focus: the button hides it, like its −, and shows it again with the focus.
    expect(layout.tools.entities.visible).toBe(true);
    button?.click();
    expect(layout.tools.entities.visible).toBe(false);
    button?.click();
    expect(layout.tools.entities.visible).toBe(true);
    await until(() => document.activeElement?.getAttribute("data-tool") === "entities");
    button?.click();
    expect(layout.tools.entities.visible).toBe(false);
    // Pressing it keeps the focus where it is.
    const down = new MouseEvent("mousedown", { bubbles: true, cancelable: true });
    button?.dispatchEvent(down);
    expect(down.defaultPrevented).toBe(true);
  });

  describe("a floating tool window", () => {
    afterEach(() => vi.unstubAllGlobals());

    /** Entities floating at `x`/`y`, in a window whose size `resize` sets. */
    function float(x: number, y: number) {
      let measured: (entries: { contentRect: { width: number; height: number } }[]) => void = () => undefined;
      vi.stubGlobal("ResizeObserver", class {
        constructor(callback: typeof measured) { measured = callback; }
        observe() {}
        disconnect() {}
      });
      const layout = new ToolLayout();
      layout.setMode("entities", "float");
      layout.setFloat("entities", { x, y, w: 340, h: 440 });
      mountTest(ToolArea, {
        target: document.body,
        props: {
          layout,
          editor: createRawSnippet(() => ({ render: () => "<main></main>" })),
          tool: createRawSnippet((id: () => string) => ({ render: () => `<section data-tool="${id()}"><div class="pane-h"><b>Title</b><input /></div></section>` })),
        },
      });
      flushSync();
      const resize = (width: number, height: number) => {
        measured([{ contentRect: { width, height } }]);
        flushSync();
      };
      const place = () => {
        const { left, top } = document.querySelector<HTMLElement>(".float")!.style;
        return [left, top];
      };
      return { layout, resize, place };
    }

    function pull(selector: string, dx: number, dy: number): PointerEvent {
      const at = (type: string, x: number, y: number) => new PointerEvent(type, { bubbles: true, cancelable: true, button: 0, buttons: type === "pointerup" ? 0 : 1, clientX: x, clientY: y });
      const down = at("pointerdown", 500, 500);
      document.querySelector(`.float ${selector}`)?.dispatchEvent(down);
      window.dispatchEvent(at("pointermove", 500 + dx, 500 + dy));
      window.dispatchEvent(at("pointerup", 500 + dx, 500 + dy));
      flushSync();
      return down;
    }

    it("stays_in_reach_in_a_smaller_window", () => {
      const { layout, resize, place } = float(1500, 900);
      resize(1920, 1000);
      expect(place()).toEqual(["1500px", "900px"]);
      resize(1000, 600);
      expect(place()).toEqual(["920px", "564px"]);
      // Only shown there: with the room back it is where it was.
      expect(layout.floats.entities).toMatchObject({ x: 1500, y: 900 });
      resize(1920, 1000);
      expect(place()).toEqual(["1500px", "900px"]);
      // Moved, it starts where it shows.
      resize(1000, 600);
      pull("b", -100, -50);
      expect(layout.floats.entities).toMatchObject({ x: 820, y: 514 });
    });

    it("moves_by_its_head_but_not_by_the_field_in_it", () => {
      const { layout } = float(100, 50);
      const down = pull("input", 30, 30);
      expect(down.defaultPrevented).toBe(false);
      expect(layout.floats.entities).toMatchObject({ x: 100, y: 50 });
      pull("b", 30, 30);
      expect(layout.floats.entities).toMatchObject({ x: 130, y: 80 });
    });

    it("a_hand_that_trembles_in_a_double_click_keeps_the_size_to_go_back_to", () => {
      const { layout, resize } = float(100, 50);
      resize(1000, 600);
      const double = () => {
        pull("b", 1, 1);
        document.querySelector(".float b")!.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
        flushSync();
      };
      double();
      expect(layout.floats.entities).toEqual({ x: 0, y: 0, w: 1000, h: 600 });
      double();
      expect(layout.floats.entities).toEqual({ x: 100, y: 50, w: 340, h: 440 });
    });
  });

  it("the_menu_of_a_tool_window_maximizes_it_and_restores_its_size", () => {
    mockEntities();
    const { layout } = mountEntities();
    const before = { ...layout.sizes };
    const entry = () => document.querySelector<HTMLElement>('.menu-pop [data-action="tool.toggleSize"]');
    const open = () => {
      document.querySelector<HTMLButtonElement>('[aria-label="Entities Options"]')!.click();
      flushSync();
    };
    layout.room = { width: 1200, height: 900 };
    open();
    expect(entry()?.textContent?.trim()).toBe("Maximize");
    entry()!.click();
    flushSync();
    expect(layout.sizes.left).toBeGreaterThan(before.left);
    open();
    expect(entry()?.textContent?.trim()).toBe("Restore Size");
    entry()!.click();
    flushSync();
    expect(layout.sizes).toEqual(before);
    // Its own window has the buttons of the system.
    layout.setMode("entities", "window");
    flushSync();
    open();
    expect(document.querySelector(".menu-pop")).not.toBeNull();
    expect(entry()).toBeNull();
  });

  describe("an entity moved in the tree", () => {
    /** Machine and Asset with CNC below Machine; after the move CNC is below Asset and, first, still below Machine. */
    async function movable(moved: () => Promise<void> = async () => {}) {
      let after = false;
      mockIPC(async (cmd, args) => {
        const a = args as Record<string, unknown>;
        if (cmd === "reparent") {
          await moved();
          after = true;
          return { revision: 2 };
        }
        if (cmd === "entity_kinds") return { revision: 1, kinds: [{ kind: "Class", count: 3 }] };
        if (cmd === "entity_path") return a.iri === "http://e/CNC" ? { kind: "Class", path: ["http://e/Machine", "http://e/CNC"], places: [0, 0] } : null;
        if (cmd !== "entity_children") return null;
        const nodes = a.parent === null ? [entity("Machine", false, 1), entity("Asset", false, after ? 201 : 0)]
          : a.parent === "http://e/Machine" ? [entity("CNC")]
          // Behind the first page of its new siblings.
          : [...Array.from({ length: 200 }, (_, i) => entity(`Part${i}`)), entity("CNC")];
        const offset = a.offset as number;
        return { revision: 1, total: nodes.length, offset, nodes: nodes.slice(offset, offset + (a.limit as number)) };
      });
      mockWindows("main");
      mountEntities();
      const row = (name: string) => [...document.querySelectorAll<HTMLElement>('[data-tool="entities"] [role="treeitem"]')].find((r) => text(r).endsWith(name));
      const expand = (name: string) => row(name)!.querySelector<HTMLElement>(".tchev")!.click();
      await until(() => row("Classes3") !== undefined);
      expand("Classes3");
      await until(() => row("Machine") !== undefined);
      expand("Machine");
      await until(() => row("CNC") !== undefined);
      document.elementFromPoint = () => row("Asset")!;
      const at = (type: string, x: number, buttons = 1) => new PointerEvent(type, { bubbles: true, cancelable: true, button: 0, buttons, clientX: x, clientY: 10 });
      return {
        drop: () => {
          row("CNC")!.querySelector(".tmain")!.dispatchEvent(at("pointerdown", 10));
          window.dispatchEvent(at("pointermove", 40));
          window.dispatchEvent(at("pointerup", 40, 0));
        },
        selected: () => document.querySelector<HTMLElement>('[data-tool="entities"] [role="treeitem"][aria-selected="true"]')?.dataset.key?.split("\u0000") ?? null,
      };
    }
    afterEach(() => Reflect.deleteProperty(document, "elementFromPoint"));
    const inTree = () => document.activeElement?.closest('[role="tree"]') != null;

    it("is_selected_below_the_parent_it_went_to", async () => {
      const { drop, selected } = await movable();
      drop();
      await until(() => selected()?.at(-1) === "http://e/CNC");
      expect(selected()).toEqual(["kind:Class", "http://e/Asset", "http://e/CNC"]);
      await until(inTree);
    });

    it("takes_no_focus_from_a_user_who_went_on", async () => {
      let done!: () => void;
      const { drop, selected } = await movable(() => new Promise((resolve) => (done = resolve)));
      const field = document.body.appendChild(document.createElement("input"));
      drop();
      await until(() => done !== undefined);
      field.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
      field.focus();
      done();
      await new Promise((resolve) => setTimeout(resolve, 50));
      expect(document.activeElement).toBe(field);
      expect(selected()).toBeNull();
    });
  });

  it("tools_only_on_hover_or_focus", () => {
    mockEntities();
    mountEntities();
    // Shown by CSS on :hover and :focus-within; the head always has them, in a fixed order.
    const tools = [...document.querySelectorAll('[data-tool="entities"] .ptools button')].map((b) => b.getAttribute("aria-label"));
    expect(tools).toEqual(["New Class", "Locate Current Entity", "Expand Selected", "Collapse All"]);
    // Nothing to locate without an entity tab, nothing to expand without a selection.
    const button = (label: string) => document.querySelector<HTMLButtonElement>(`[data-tool="entities"] [aria-label="${label}"]`);
    expect(button("Locate Current Entity")?.disabled).toBe(true);
    expect(button("Expand Selected")?.disabled).toBe(true);
  });

  it("locate_follows_what_the_editor_shows", async () => {
    // With and without the focus mode, and with no tab at all.
    mockEntities();
    const { ws } = mountEntities();
    const locate = () => document.querySelector<HTMLButtonElement>('[data-tool="entities"] [aria-label="Locate Current Entity"]');
    expect(locate()?.disabled).toBe(true);
    ws.openTab({ type: "entity", iri: "http://e/Machine" }, "Machine", "Class");
    flushSync();
    expect(locate()?.disabled).toBe(false);
    ws.openTab({ type: "ontology", doc: 1 }, "mfg", "Ontology");
    flushSync();
    expect(locate()?.disabled).toBe(true);
    ws.enterFocus();
    flushSync();
    expect(locate()?.disabled).toBe(true);
    ws.select({ type: "entity", iri: "http://e/CNC" }, "CNC", "Class");
    ws.openTab({ type: "entity", iri: "http://e/CNC" }, "CNC", "Class");
    flushSync();
    expect(ws.tab(ws.active)?.target).toEqual({ type: "entity", iri: "http://e/CNC" });
    expect(locate()?.disabled).toBe(false);
    ws.exitFocus();
    for (const tab of [...ws.tabs]) ws.closeTab(tab.id);
    flushSync();
    expect(ws.tabs).toEqual([]);
    expect(locate()?.disabled).toBe(true);
  });

  it("selection_opens_the_preview_tab_when_set", () => {
    mockEntities();
    const { ws } = mountEntities();
    const machine = { type: "entity", iri: "http://e/Machine" } as const;
    const cnc = { type: "entity", iri: "http://e/CNC" } as const;
    uiSettings.current = uiSettingsOf({ previewOnSelect: false });
    ws.select(machine, "Machine", "Class");
    flushSync();
    expect(ws.tabs).toEqual([]);
    uiSettings.current = uiSettingsOf({ previewOnSelect: true });
    ws.select(cnc, "CNC", "Class");
    flushSync();
    expect(ws.previewTab?.target).toEqual(cnc);
    expect(ws.tab(ws.active)?.preview).toBe(true);
    // The open preview tab shows the next selection; no second one opens.
    ws.select(machine, "Machine", "Class");
    flushSync();
    expect(ws.tabs.length).toBe(1);
    expect(ws.previewTab?.target).toEqual(machine);
    // A selection a tab shows already opens no preview tab.
    for (const tab of [...ws.tabs]) ws.closeTab(tab.id);
    ws.openTab(cnc, "CNC", "Class");
    ws.select(cnc, "CNC", "Class");
    flushSync();
    expect(ws.tabs.length).toBe(1);
    expect(ws.previewTab).toBeUndefined();
    // In focus mode the focused tab shows it instead.
    for (const tab of [...ws.tabs]) ws.closeTab(tab.id);
    ws.openTab(cnc, "CNC", "Class");
    ws.enterFocus();
    ws.select(machine, "Machine", "Class");
    flushSync();
    expect(ws.previewTab).toBeUndefined();
    ws.exitFocus();
  });

  it("one_click_toggles_an_entity_category_only_once_even_on_double_click", async () => {
    mockEntities();
    mountEntities();
    await until(() => rows().length === 2);
    const category = () => document.querySelector<HTMLElement>('[data-tool="entities"] .grp')!;
    category().click();
    await until(() => rows().includes("Cowl:Thing"));
    category().dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 2 }));
    category().dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
    flushSync();
    expect(rows()).toContain("Cowl:Thing");
    category().click();
    await until(() => rows().length === 2);
  });

  it("imported_italic_with_lock", async () => {
    mockEntities();
    mountEntities();
    await until(() => rows().length === 2);
    expect(rows()).toEqual(["Classes3", "Datatypes0"]);
    document.querySelector<HTMLButtonElement>('[data-tool="entities"] .tchev')?.click();
    await until(() => rows().includes("Cowl:Thing"));
    const thing = [...document.querySelectorAll<HTMLButtonElement>('[data-tool="entities"] .tchev')][1];
    thing.click();
    await until(() => rows().includes("CMachine"));
    const process = [...document.querySelectorAll('[data-tool="entities"] [data-iri="http://e/Process"]')][0];
    expect(process.classList.contains("ro")).toBe(true);
    // The tooltip sits on the lock only, and the row shows no context popup.
    expect(process.getAttribute("title")).toBeNull();
    expect(process.closest(".trow")?.querySelector('[title="Imported, Read-Only"]')?.classList.contains("lk")).toBe(true);
    expect(document.querySelector('[data-tool="entities"] [data-ref], [data-tool="entities"] [data-doc]')).toBeNull();
    const machine = document.querySelector('[data-iri="http://e/Machine"]');
    expect(machine?.classList.contains("ro")).toBe(false);
  });

  it("single_click_selects_double_click_opens", async () => {
    mockEntities();
    const { ws } = mountEntities();
    await until(() => rows().length === 2);
    document.querySelector<HTMLButtonElement>('[data-tool="entities"] .tchev')?.click();
    await until(() => rows().includes("Cowl:Thing"));
    [...document.querySelectorAll<HTMLButtonElement>('[data-tool="entities"] .tchev')][1].click();
    await until(() => rows().includes("CMachine"));
    const machine = document.querySelector('[data-iri="http://e/Machine"]')?.closest<HTMLButtonElement>(".tmain");
    // A click selects, for the preview tab; it opens nothing.
    machine?.click();
    expect(ws.tabs).toEqual([]);
    expect(ws.selection).toEqual({ target: { type: "entity", iri: "http://e/Machine" }, title: "Machine", kind: "Class" });
    machine?.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
    expect(ws.tab(ws.active)?.target).toEqual({ type: "entity", iri: "http://e/Machine" });
    expect(ws.tab(ws.active)?.title).toBe("Machine");
    flushSync();
    // What is selected tells the rows apart, not the active tab: the row looks as before once another one is selected.
    const row = () => document.querySelector('[data-iri="http://e/Machine"]')?.closest(".trow");
    expect(row()?.getAttribute("aria-selected")).toBe("true");
    document.querySelector<HTMLElement>('[data-iri="owl:Thing"]')?.closest<HTMLButtonElement>(".tmain")?.click();
    flushSync();
    expect(row()?.getAttribute("aria-selected")).toBe("false");
    expect([...(row()?.classList ?? [])].filter((name) => !name.startsWith("svelte-"))).toEqual(["trow"]);
  });

  it("select_in_entities_window_opens_the_path", async () => {
    mockIPC((cmd, args) => {
      const a = args as Record<string, unknown>;
      switch (cmd) {
        case "entity_kinds":
          return { revision: 1, kinds: [{ kind: "Class", count: 3 }] };
        case "entity_children":
          if (a.parent === null) return { revision: 1, total: 1, offset: 0, nodes: [{ ...entity("owl:Thing", false, 2), iri: "owl:Thing" }] };
          if (a.parent === "owl:Thing") return { revision: 1, total: 2, offset: 0, nodes: [entity("Machine", false, 1), entity("Process", true)] };
          return { revision: 1, total: 1, offset: 0, nodes: [entity("CNC")] };
        case "entity_path":
          return { kind: "Class", path: ["owl:Thing", "http://e/Machine", "http://e/CNC"], places: [0, 0, 0] };
        default:
          return null;
      }
    });
    mockWindows("main");
    const ws = new Workspace();
    let located = 0;
    component = mountTest(EntitiesTool, {
      target: document.body,
      props: { ws, layout: new ToolLayout(), locate: { iri: "http://e/CNC" }, onlocated: () => located++ },
    });
    // Opened down to CNC, which is selected.
    await until(() => rows().includes("CCNC"));
    // Each row with the badge of its kind.
    expect(rows()).toEqual(["Classes3", "Cowl:Thing", "CMachine", "CCNC", "CProcess"]);
    expect(document.querySelector('[data-tool="entities"] [aria-selected="true"]')?.textContent).toContain("CNC");
    expect(located).toBe(1);
  });

  it("selecting_an_entity_the_ontology_filter_hides_says_so", async () => {
    const all = (args: Record<string, unknown>) => (args.scope as { mode: string }).mode === "All";
    mockIPC((cmd, raw) => {
      const args = raw as Record<string, unknown>;
      const nodes = [entity("Process"), ...(all(args ?? {}) ? [entity("Machine")] : [])];
      switch (cmd) {
        case "entity_kinds":
          return { revision: 1, kinds: [{ kind: "Class", count: nodes.length }] };
        case "entity_children":
          return { revision: 1, total: nodes.length, offset: 0, nodes };
        case "entity_path":
          // The filter hides the machine; no list has the other one.
          return args.iri === "http://e/Machine" && all(args) ? { kind: "Class", path: ["http://e/Machine"], places: [1] } : null;
        default:
          return null;
      }
    });
    mockWindows("main");
    const ws = new Workspace();
    ws.setToolScope("entities", { mode: "Current", chosen: [] });
    const select = async (iri: string) => {
      if (component) await unmountTest(component);
      component = mountTest(EntitiesTool, { target: document.body, props: { ws, layout: new ToolLayout(), locate: { iri } } });
    };
    await select("http://e/Machine");
    const note = () => document.querySelector('[data-tool="entities"] .note');
    await until(() => note() !== null);
    expect(note()?.textContent).toContain("Hidden by the filter");
    // The filter stays as it was chosen, until the button ends it.
    expect(ws.treeScope("entities").mode).toBe("Current");
    note()?.querySelector("button")?.click();
    await until(() => document.querySelector('[data-tool="entities"] [aria-selected="true"]')?.textContent?.includes("Machine") === true);
    expect(ws.treeScope("entities").mode).toBe("All");
    expect(note()).toBeNull();
    expect(document.activeElement?.getAttribute("role")).toBe("tree");
    // Another filter says nothing about it any more, and neither does an entity that no filter hides.
    ws.setToolScope("entities", { mode: "Current", chosen: [] });
    await select("http://e/Machine");
    await until(() => note() !== null);
    ws.setToolScope("entities", { mode: "Closure", chosen: [] });
    flushSync();
    expect(note()).toBeNull();
    await select("http://e/Gone");
    await until(() => rows().length > 0);
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(note()).toBeNull();
  });

  /** A core whose classes are `classes()` at the top, and what it says about changes. */
  function mockClasses(classes: () => string[], calls: string[] = []) {
    mockIPC(
      (cmd, raw) => {
        const args = raw as Record<string, unknown>;
        calls.push(cmd);
        const hidden = (args?.scope as { mode?: string } | undefined)?.mode === "Current";
        switch (cmd) {
          case "entity_kinds":
            return { revision: 1, kinds: [{ kind: "Class", count: classes().length }] };
          case "entity_children":
            return { revision: 1, total: classes().length, offset: 0, nodes: hidden ? [] : classes().map((name) => entity(name)) };
          case "entity_path": {
            const at = classes().findIndex((name) => `http://e/${name}` === args.iri);
            return at < 0 || hidden ? null : { kind: "Class", path: [args.iri], places: [at] };
          }
          default:
            return null;
        }
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
  }
  const chosen = () => [...document.querySelectorAll('[data-tool="entities"] [aria-selected="true"]')].map((row) => row.textContent?.trim());
  const changed = (revision: number) =>
    emitCore("ModelChanged", {
      revision, label: foreign("Change"), changed_docs: [3], changed_iris: [], headers: [], prefixes: [], texts: [3], saved: [],
      current_ontology: false, current: null, documents_added: [], documents_removed: [], documents_moved: [], undo_forgotten: [],
      axioms: { added: [], removed: [], replaced: [] }, rerender: false, input: null,
    });

  it("an_entity_made_just_now_is_selected_in_a_list_that_shows", async () => {
    let classes = ["Machine"];
    mockClasses(() => classes);
    const ws = new Workspace();
    const goals = new ListGoals(() => "/p");
    const props = { ws, layout: new ToolLayout(), get locate() { return goals.locateEntity; }, onlocated: () => goals.entityTaken() };
    const select = (iri: string) => goals.ask({ project: "/p", goal: { type: "Entity", iri } });
    ws.listen();
    component = mountTest(EntitiesTool, { target: document.body, props });
    await until(() => rows().length === 1);
    document.querySelector<HTMLButtonElement>('[data-tool="entities"] .tchev')?.click();
    await until(() => rows().includes("CMachine"));
    // Asked as soon as the core has it, before the list hears of the change.
    classes = ["Drill", "Machine"];
    select("http://e/Drill");
    flushSync();
    await until(() => chosen().length === 1);
    expect(chosen()[0]).toContain("Drill");
    expect(rows()).toEqual(["Classes2", "CDrill", "CMachine"]);
    // And while a reading the change caused is still under way.
    classes = ["Bolt", "Drill", "Machine"];
    await changed(2);
    await new Promise((resolve) => setTimeout(resolve, 140));
    select("http://e/Bolt");
    flushSync();
    await until(() => chosen()[0]?.includes("Bolt") === true);
  });

  it("nothing_is_said_of_an_entity_that_is_gone", async () => {
    let classes = ["Drill", "Machine"];
    mockClasses(() => classes);
    const ws = new Workspace();
    ws.listen();
    ws.setToolScope("entities", { mode: "Current", chosen: [] });
    component = mountTest(EntitiesTool, { target: document.body, props: { ws, layout: new ToolLayout(), locate: { iri: "http://e/Drill" } } });
    const note = () => document.querySelector('[data-tool="entities"] .note');
    await until(() => note() !== null);
    // Another change leaves the line.
    classes = ["Drill"];
    await changed(2);
    await new Promise((resolve) => setTimeout(resolve, 250));
    expect(note()).not.toBeNull();
    classes = [];
    await changed(3);
    await until(() => note() === null);
  });

  it("deleting_the_selected_entity_selects_no_other", async () => {
    let classes = ["Drill", "Machine"];
    mockClasses(() => classes);
    const { ws } = mountEntities();
    ws.listen();
    const deleted: string[][] = [];
    vi.spyOn(ws, "requestDelete").mockImplementation((iris) => void deleted.push(iris));
    await until(() => rows().length === 1);
    document.querySelector<HTMLButtonElement>('[data-tool="entities"] .tchev')?.click();
    await until(() => rows().includes("CDrill"));
    const tree = document.querySelector<HTMLElement>('[data-tool="entities"] [role="tree"]')!;
    [...document.querySelectorAll('[data-tool="entities"] [role="treeitem"]')][1].querySelector(".tmain")?.dispatchEvent(new MouseEvent("click", { bubbles: true }));
    flushSync();
    key(tree, "Delete");
    expect(deleted).toEqual([["http://e/Drill"]]);
    classes = ["Machine"];
    await changed(2);
    await until(() => !rows().includes("CDrill"));
    // The keys go on from the row above, which is not selected.
    expect(chosen()).toEqual([]);
    expect(tree.getAttribute("aria-activedescendant")).toBe(document.querySelector('[data-tool="entities"] [role="treeitem"]')?.id);
    key(tree, "Delete");
    expect(deleted).toHaveLength(1);
  });

  it("tree_expansion_survives_mode_change", async () => {
    mockEntities();
    const { ws } = mountEntities();
    await until(() => rows().length === 2);
    document.querySelector<HTMLButtonElement>('[data-tool="entities"] .tchev')?.click();
    await until(() => rows().includes("Cowl:Thing"));
    // Another mode rebuilds the tool window: what was open opens again.
    if (component) await unmountTest(component);
    component = null;
    expect(ws.trees.entities?.open).toContain("kind:Class");
    component = mountTest(EntitiesTool, { target: document.body, props: { ws, layout: new ToolLayout() } });
    await until(() => rows().includes("Cowl:Thing"));
  });

  it("keyboard_navigation", async () => {
    mockEntities();
    const { ws } = mountEntities();
    await until(() => rows().length === 2);
    const tree = document.querySelector('[data-tool="entities"] [role="tree"]') as HTMLElement;
    key(tree, "ArrowDown");
    key(tree, "ArrowRight");
    await until(() => rows().includes("Cowl:Thing"));
    key(tree, "ArrowRight");
    key(tree, "ArrowRight");
    await until(() => rows().includes("CMachine"));
    // owl:Thing is selected and open: down to its first child.
    key(tree, "ArrowDown");
    flushSync();
    expect(text(document.querySelector('[aria-selected="true"]'))).toBe("CMachine");
    key(tree, "Enter");
    expect(ws.tab(ws.active)?.target).toEqual({ type: "entity", iri: "http://e/Machine" });
    key(tree, "ArrowLeft");
    flushSync();
    expect(text(document.querySelector('[aria-selected="true"]'))).toBe("Cowl:Thing");
  });

  it("a_clicked_row_leaves_the_focus_on_the_tree", async () => {
    mockEntities();
    mountEntities();
    await until(() => rows().length === 2);
    const tree = document.querySelector('[data-tool="entities"] [role="tree"]') as HTMLElement;
    // A click focuses the row's button; the tree takes the focus back, so the arrow keys keep selecting once the row
    // has left the rendered range (it would take the focus with it).
    const row = document.querySelector<HTMLButtonElement>('[data-tool="entities"] .tmain');
    row?.focus();
    row?.click();
    expect(document.activeElement).toBe(tree);
    document.querySelector<HTMLButtonElement>('[data-tool="entities"] .tchev')?.focus();
    expect(document.activeElement).toBe(tree);
  });

  it("nothing_is_deleted_that_is_not_selected", async () => {
    mockIPC((cmd, args) => {
      if (cmd === "entity_kinds") return { revision: 1, kinds: [{ kind: "Class", count: 2 }] };
      if (cmd === "entity_children") return { revision: 1, total: 2, offset: 0, nodes: [entity("Machine"), entity("Process")] };
      if (cmd === "project_files") {
        const file = (name: string) => ({ name, path: name, kind: "Other", doc: null, editable: false, current: false, has_children: false, new_file_folder: "" });
        return { revision: 1, folder: (args as { folder: string }).folder ?? "", entries: [file("a.md"), file("b.md")] };
      }
      return null;
    });
    mockWindows("main");
    const ws = new Workspace();
    ws.project = { revision: 1, root: "/p", documents: [], current: null, name: "p", has_settings: true };
    const deleted: string[][] = [];
    vi.spyOn(ws, "requestDelete").mockImplementation((iris) => void deleted.push(iris));
    vi.spyOn(ws.dialog, "replace").mockImplementation((next) => {
      if (next.type === "deleteFiles") deleted.push(next.value);
      return next;
    });
    for (const [tool, name, one, other] of [
      [EntitiesTool, "entities", "http://e/Machine", "http://e/Process"],
      [ProjectTool, "project", "a.md", "b.md"],
    ] as const) {
      component = mountTest(tool, { target: document.body, props: { ws, layout: new ToolLayout() } });
      const all = () => [...document.querySelectorAll<HTMLElement>(`[data-tool="${name}"] [role="treeitem"]`)];
      await until(() => all().length > 0);
      if (name === "entities") all()[0].querySelector<HTMLElement>(".tchev")?.click();
      await until(() => all().length === 3);
      const tree = document.querySelector<HTMLElement>(`[data-tool="${name}"] [role="tree"]`)!;
      const press = (at: number, ctrlKey = false) => {
        all()[at].querySelector(".tmain")?.dispatchEvent(new MouseEvent("click", { bubbles: true, ctrlKey }));
        flushSync();
      };
      const chosen = () => all().flatMap((row, i) => (row.getAttribute("aria-selected") === "true" ? [i] : []));
      const menus = () => document.querySelectorAll('[role="menu"]').length;
      deleted.length = 0;
      press(1);
      key(tree, "Delete");
      expect(deleted).toEqual([[one]]);
      // Taken out of the selection again: the frame shows where the keys are, and nothing is selected.
      press(1, true);
      expect(chosen()).toEqual([]);
      key(tree, "Delete");
      expect(deleted).toEqual([[one]]);
      // The menu key and a right click select the row they are for.
      expect(menus()).toBe(0);
      key(tree, "ContextMenu");
      flushSync();
      expect(chosen()).toEqual([1]);
      await until(() => menus() === 1);
      key(document.querySelector('[role="menu"]')!, "Escape");
      await until(() => menus() === 0);
      press(1, true);
      all()[2].dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
      flushSync();
      expect(chosen()).toEqual([2]);
      await until(() => menus() === 1);
      key(document.querySelector('[role="menu"]')!, "Escape");
      await until(() => menus() === 0);
      key(tree, "Delete");
      expect(deleted).toEqual([[one], [other]]);
      await unmountTest(component);
      component = null;
    }
  });

  it("project_files_with_icons_lock_and_current", async () => {
    mockIPC((cmd) => {
      if (cmd === "project_files")
        return {
          revision: 1,
          folder: "",
          entries: [
            { name: "imports", path: "imports", kind: "Folder", doc: null, editable: false, current: false, has_children: true, new_file_folder: "imports" },
            { name: "catalog-v001.xml", path: "catalog-v001.xml", kind: "Catalog", doc: null, editable: false, current: false, has_children: false, new_file_folder: "" },
            { name: "mfg.ttl", path: "mfg.ttl", kind: "Ontology", doc: 3, editable: true, current: true, has_children: false, new_file_folder: "" },
            { name: "bfo.owl", path: "bfo.owl", kind: "Ontology", doc: 4, editable: false, current: false, has_children: false, new_file_folder: "" },
            { name: "README.md", path: "README.md", kind: "Other", doc: null, editable: false, current: false, has_children: false, new_file_folder: "" },
          ],
        };
      return null;
    });
    mockWindows("main");
    const ws = new Workspace();
    ws.project = { revision: 1, root: "/p/acme-mfg", documents: [], current: 3, name: "Acme Manufacturing", has_settings: true };
    component = mountTest(ProjectTool, { target: document.body, props: { ws, layout: new ToolLayout() } });
    const texts = () => [...document.querySelectorAll('[data-tool="project"] [role="treeitem"]')].map(text);
    await until(() => texts().length === 6);
    // The display name and the path.
    expect(texts()[0]).toContain("AcmeManufacturing");
    expect(texts()[0]).toContain("/p/acme-mfg");
    expect(texts().slice(1)).toEqual(["imports", "catalog-v001.xml", "mfg.ttlWorkingOntology", "bfo.owl", "README.md"]);
    expect(document.querySelector('[data-doc-id="4"]')?.classList.contains("ro")).toBe(true);
    const mfg = document.querySelector('[data-doc-id="3"]')?.closest<HTMLButtonElement>(".tmain");
    mfg?.click();
    expect(ws.tabs).toEqual([]);
    expect(ws.selection?.target).toEqual({ type: "ontology", doc: 3 });
    mfg?.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
    expect(ws.tab(ws.active)?.target).toEqual({ type: "ontology", doc: 3 });
    expect(document.querySelector('[data-tool="project"] [data-doc]')).toBeNull();
    // Shift+F6 on the root renames the project.
    const tree = document.querySelector<HTMLElement>('[data-tool="project"] [role="tree"]');
    tree?.dispatchEvent(new KeyboardEvent("keydown", { key: "Home", bubbles: true }));
    tree?.dispatchEvent(new KeyboardEvent("keydown", { key: "F6", shiftKey: true, bubbles: true }));
    expect(ws.dialog.current?.type).toBe("renameProject");
  });

  it("new_file_menu_uses_the_folder_supplied_by_the_core", async () => {
    mockIPC((cmd) => {
      if (cmd === "project_files") return {
        revision: 1, folder: "",
        entries: [{ name: "starter.ttl", path: "starter.ttl", kind: "Ontology", doc: 1,
          editable: true, current: true, has_children: false, new_file_folder: "native/folder" }],
      };
      return null;
    });
    mockWindows("main");
    const ws = new Workspace();
    ws.project = { revision: 1, root: "/p", documents: [], current: 1, name: "p", has_settings: true };
    component = mountTest(ProjectTool, { target: document.body, props: { ws, layout: new ToolLayout() } });
    const add = () => document.querySelector<HTMLButtonElement>('[aria-label="New…"]');
    const open = async () => {
      add()?.click();
      const textFile = () => [...document.querySelectorAll<HTMLButtonElement>(".menu-pop .mi")]
        .find((button) => button.textContent?.includes("Text File"));
      await until(() => textFile() !== undefined);
      textFile()?.click();
      return ws.dialog.find("newFile")?.value;
    };
    const file = () => document.querySelector('[data-doc-id="1"]')?.closest<HTMLButtonElement>(".tmain") ?? null;
    await until(() => file() !== null);
    expect(await open()).toEqual({ kind: "Text", folder: "" });
    const root = document.querySelector<HTMLButtonElement>('[data-tool="project"] [role="treeitem"] .tmain');
    root?.click();
    expect(await open()).toEqual({ kind: "Text", folder: "" });
    file()?.click();
    expect(await open()).toEqual({ kind: "Text", folder: "native/folder" });
  });

  it("empty_folder_not_expandable", async () => {
    mockIPC((cmd) => {
      if (cmd === "project_files")
        return {
          revision: 1,
          folder: "",
          entries: [
            { name: "full", path: "full", kind: "Folder", doc: null, editable: false, current: false, new_file_folder: "full", has_children: true },
            { name: "empty", path: "empty", kind: "Folder", doc: null, editable: false, current: false, new_file_folder: "empty", has_children: false },
          ],
        };
      return null;
    });
    mockWindows("main");
    const ws = new Workspace();
    ws.project = { revision: 1, root: "/p", documents: [], current: null, name: "p", has_settings: true };
    component = mountTest(ProjectTool, { target: document.body, props: { ws, layout: new ToolLayout() } });
    const item = (name: string) =>
      [...document.querySelectorAll<HTMLElement>('[data-tool="project"] [role="treeitem"]')].find((r) => text(r) === name);
    await until(() => item("empty") !== undefined);
    expect(item("full")?.getAttribute("aria-expanded")).toBe("false");
    expect(item("empty")?.hasAttribute("aria-expanded")).toBe(false);
  });

  it("external_files_and_online_resources", async () => {
    // Only roots that are not empty; read-only; a double click opens.
    const lib = { name: "lib.ttl", path: "/lib/lib.ttl", doc: 5, iri: "http://e/lib", via: "catalog-v001.xml", fetched: null, address: null };
    let web: unknown[] = [];
    const refreshed: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd === "refresh_import") return refreshed.push(args);
      if (cmd === "project_files")
        return { revision: 1, folder: "", entries: [{ name: "mfg.ttl", path: "mfg.ttl", kind: "Ontology", doc: 3, editable: true, current: true, new_file_folder: "", has_children: false }] };
      if (cmd === "project_external") return { revision: 1, files: [lib], web };
      return null;
    });
    mockWindows("main");
    const ws = new Workspace();
    ws.project = { revision: 1, root: "/p", documents: [], current: 3, name: "p", has_settings: true };
    component = mountTest(ProjectTool, { target: document.body, props: { ws, layout: new ToolLayout() } });
    const texts = () => [...document.querySelectorAll('[data-tool="project"] [role="treeitem"]')].map(text);
    await until(() => texts().some((t) => t.startsWith("ExternalFiles")));
    expect(texts().some((t) => t.startsWith("OnlineResources"))).toBe(false);
    const group = [...document.querySelectorAll<HTMLElement>('[data-tool="project"] .tchev')].at(-1);
    group?.click();
    await until(() => texts().some((t) => t.startsWith("lib.ttl")));
    expect(texts().find((t) => t.startsWith("lib.ttl"))).toBe("lib.ttl/lib·viacatalog-v001.xml");
    const row = document.querySelector('[data-tool="project"] [data-doc-id="5"]');
    expect(row?.classList.contains("ro")).toBe(true);
    row?.closest<HTMLElement>(".tmain")?.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
    expect(ws.tab(ws.active)?.target).toEqual({ type: "ontology", doc: 5 });
    // A web import comes with the next model change.
    web = [{ name: "http://e/web", path: "/cache/x.ttl", doc: 6, iri: "http://mapped/v2", via: null, cached: { checked_ms: Date.now() - 2 * 3600 * 1000, stale: false }, address: "http://mapped/web" }];
    const model = ws.treeModels.get("project") as unknown as { refresh(): Promise<void> } | undefined;
    await model?.refresh();
    await until(() => texts().some((t) => t.startsWith("OnlineResources")));
    expect(texts().find((t) => t.startsWith("OnlineResources"))).toBe("OnlineResources1");
    [...document.querySelectorAll<HTMLElement>('[data-tool="project"] .tchev')].at(-1)?.click();
    const button = () => document.querySelector<HTMLButtonElement>('[data-tool="project"] button[aria-label^="Refresh "]');
    await until(() => button() !== null);
    button()?.click();
    await until(() => refreshed.length === 1);
    expect(refreshed).toEqual([{ address: "http://mapped/web" }]);
    // Its server was asked and not reached: the copy may be out of date.
    web = [{ ...(web[0] as { cached: object }), cached: { checked_ms: Date.now() - 2 * 3600 * 1000, stale: true } }];
    await emitCore("ImportsAsked", { revision: 1 });
    await until(() => texts().some((t) => t.includes("Possibly")));
    expect(texts().find((t) => t.includes("Possibly"))?.replace(/\W/g, "")).toContain("Cached2HoursAgoPossiblyOutofDate");
  });

  it("double_click_other_file_opens_text_tab", async () => {
    mockIPC((cmd, args) => {
      if (cmd === "project_files")
        return {
          revision: 1,
          folder: "",
          entries: [
            { name: "catalog-v001.xml", path: "catalog-v001.xml", kind: "Catalog", doc: null, editable: false, current: false, has_children: false, new_file_folder: "" },
            { name: "broken.ttl", path: "broken.ttl", kind: "Ontology", doc: null, editable: false, current: false, has_children: false, new_file_folder: "" },
            { name: "logo.png", path: "logo.png", kind: "Other", doc: null, editable: false, current: false, has_children: false, new_file_folder: "" },
          ],
        };
      if (cmd === "read_file") {
        const path = (args as { path: string }).path;
        if (path === "logo.png") throw { code: "Binary", message: foreign("binary"), rejection: null, field: null, unsaved: null };
        return { path, text: `text of ${path}`, hash: "h" };
      }
      return null;
    });
    mockWindows("main");
    const ws = new Workspace();
    ws.project = { revision: 1, root: "/p", documents: [], current: null, name: "p", has_settings: true };
    component = mountTest(ProjectTool, { target: document.body, props: { ws, layout: new ToolLayout() } });
    const row = (name: string) =>
      [...document.querySelectorAll<HTMLElement>('[data-tool="project"] .tmain')].find((r) => text(r).includes(name));
    await until(() => row("broken.ttl") !== undefined);
    // A catalog and an ontology that does not load open as text tabs.
    row("catalog-v001.xml")?.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
    await until(() => ws.tabs.length === 1);
    expect(ws.tab(ws.active)?.target).toEqual({ type: "file", path: "catalog-v001.xml" });
    expect(ws.tab(ws.active)?.kind).toBe("File");
    expect(ws.texts.get("catalog-v001.xml")?.text).toBe("text of catalog-v001.xml");
    row("broken.ttl")?.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
    await until(() => ws.tabs.length === 2);
    expect(ws.tab(ws.active)?.title).toBe("broken.ttl");
    // A click shows a file in the preview tab once one is open.
    ws.openPreview();
    row("catalog-v001.xml")?.click();
    await until(() => ws.previewTab?.key === "file:catalog-v001.xml");
    // A binary file does not open; the status bar says why.
    row("logo.png")?.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
    await until(() => ws.notice !== null);
    expect(noticeText(ws)).toBe("Cannot Open logo.png: Binary File");
    expect(ws.tabs.some((t) => t.key === "file:logo.png")).toBe(false);
  });
});

describe("locating files in the project", () => {
  /** A project with `docs/b.md` and `README.md`; the core says where a file is, relative or absolute. */
  function mockProject() {
    const readme = { name: "README.md", path: "README.md", kind: "Other", doc: null, editable: false, current: false, new_file_folder: "", has_children: false };
    const b = { name: "b.md", path: "docs/b.md", kind: "Other", doc: null, editable: false, current: false, new_file_folder: "docs", has_children: false };
    mockIPC((cmd, args) => {
      const a = args as Record<string, unknown>;
      if (cmd === "project_files") {
        if (a.folder === "docs") return { revision: 1, folder: "docs", entries: [b] };
        return { revision: 1, folder: "", entries: [{ name: "docs", path: "docs", kind: "Folder", doc: null, editable: false, current: false, new_file_folder: "docs", has_children: true }, readme] };
      }
      if (cmd === "project_external") return { revision: 1, files: [], web: [] };
      if (cmd === "project_files_filter") return { revision: 1, total: 1, entries: [b] };
      if (cmd === "project_file_path") {
        const path = String(a.path).replace(/^\/p\//, "");
        if (path === "README.md") return { path: ["README.md"], places: [1] };
        if (path === "docs/b.md") return { path: ["docs", "docs/b.md"], places: [0, 0] };
        return null;
      }
      if (cmd === "read_file") return { path: a.path, text: "text", hash: "h" };
      return null;
    });
    mockWindows("main");
    const ws = new Workspace();
    ws.project = { revision: 1, root: "/p", documents: [], current: null, name: "p", has_settings: true };
    component = mountTest(ProjectTool, { target: document.body, props: { ws, layout: new ToolLayout() } });
    windowKeys(ws);
    return ws;
  }

  const locate = () => document.querySelector<HTMLButtonElement>('[data-tool="project"] [aria-label="Locate Current File"]');
  const selected = () => text(document.querySelector('[data-tool="project"] .trow.sel'));
  const row = (name: string) => [...document.querySelectorAll<HTMLElement>('[data-tool="project"] .tmain')].find((r) => text(r) === name);

  it("a_text_file_opened_from_the_tree_is_located", async () => {
    const ws = mockProject();
    await until(() => row("README.md") !== undefined);
    row("README.md")?.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
    await until(() => ws.tabs.length === 1);
    expect(ws.tab(ws.active)?.target).toEqual({ type: "file", path: "README.md" });
    await until(() => locate()?.disabled === false);
    row("docs")?.click();
    locate()?.click();
    await until(() => selected() === "README.md");
  });

  it("locating_clears_the_filter_that_hides_the_file", async () => {
    const ws = mockProject();
    await until(() => row("README.md") !== undefined);
    const tool = document.querySelector<HTMLElement>('[data-tool="project"]');
    pressAt(tool, { key: "f", code: "KeyF", ctrlKey: true, bubbles: true });
    const field = await (async () => {
      await until(() => tool?.querySelector("input") !== null);
      return tool?.querySelector<HTMLInputElement>("input");
    })();
    if (!field) throw new Error("no filter field");
    field.value = "b";
    field.dispatchEvent(new Event("input", { bubbles: true }));
    await until(() => row("docs/b.md") !== undefined);
    await ws.openFile("/p/docs/b.md");
    await until(() => locate()?.disabled === false);
    locate()?.click();
    await until(() => selected() === "b.md");
    expect(field.value).toBe("");
    expect(row("README.md")).toBeDefined();
  });
});

describe("a tool window of one kind", () => {
  it("lists_every_entity_of_its_kind_beyond_ten_thousand", async () => {
    const total = 10_001;
    const individual = (i: number): EntityNode => ({ ...entity(`i${i}`), kind: "NamedIndividual" });
    mockIPC((cmd, args) => {
      const a = args as { parent: string | null; offset: number; limit: number; iri?: string };
      if (cmd === "entity_children" && a.parent === null) {
        const nodes = Array.from({ length: Math.max(0, Math.min(a.limit, total - a.offset)) }, (_, k) => individual(a.offset + k));
        return { revision: 1, total, offset: a.offset, nodes };
      }
      if (cmd === "entity_path") return { kind: "NamedIndividual", path: [`http://e/i${total - 1}`], places: [total - 1] };
      return null;
    });
    mockWindows("main");
    const ws = new Workspace();
    component = mountTest(EntitiesTool, { target: document.body, props: { ws, layout: new ToolLayout(), id: "individuals" } });
    const model = () => ws.treeModels.get("individuals") as unknown as { rows: { key: string; node: unknown }[]; selected: string | null } | undefined;
    await until(() => (model()?.rows.length ?? 0) === total);
    // The last one is found where it is, on the last page.
    ws.openTab({ type: "entity", iri: `http://e/i${total - 1}` }, `i${total - 1}`, "NamedIndividual");
    const locate = () => document.querySelector<HTMLButtonElement>('[aria-label="Locate Current Entity"]');
    await until(() => locate()?.disabled === false);
    locate()?.click();
    await until(() => model()?.selected === `http://e/i${total - 1}`);
    expect(model()?.rows[total - 1].node).not.toBeNull();
  });
});

describe("what takes the focus of a tool window", () => {
  it("an_opened_tree_window_names_its_tree_until_it_goes", async () => {
    mockEntities();
    const layout = new ToolLayout();
    const { ws } = mountEntities(layout);
    await until(() => document.querySelector('[data-tool="entities"] [role="tree"]') !== null);
    const tree = document.querySelector<HTMLElement>('[data-tool="entities"] [role="tree"]');
    expect(layout.focusTargets.get("entities")?.()).toBe(tree);
    if (component) unmountTest(component);
    component = null;
    flushSync();
    expect(layout.focusTargets.has("entities")).toBe(false);
    expect(ws).toBeDefined();
  });

  it("composition_keys_stay_in_the_filter", async () => {
    mockEntities();
    const { ws } = mountEntities();
    windowKeys(ws);
    await until(() => document.querySelector('[data-tool="entities"] [role="tree"]') !== null);
    const tool = document.querySelector<HTMLElement>('[data-tool="entities"]');
    pressAt(tool, { key: "f", code: "KeyF", ctrlKey: true });
    await until(() => tool?.querySelector("input") === document.activeElement);
    const field = document.activeElement as HTMLInputElement;
    field.value = "ma";
    field.dispatchEvent(new Event("input", { bubbles: true }));
    for (const init of [{ isComposing: true }, { keyCode: 229 }]) {
      for (const key of ["Escape", "ArrowDown"]) {
        const event = pressAt(field, { key, ...init });
        expect(event.defaultPrevented, key).toBe(false);
        flushSync();
        expect(document.activeElement, key).toBe(field);
        expect(field.value, key).toBe("ma");
      }
    }
    pressAt(field, { key: "Escape" });
    flushSync();
    expect(tool?.querySelector("input")).toBeNull();
  });

  it("find_opens_the_filter_of_a_tool_window_without_rows", async () => {
    mockIPC((cmd) => (cmd === "entity_kinds" ? { revision: 1, kinds: [] } : cmd === "entity_children" ? { revision: 1, total: 0, offset: 0, nodes: [] } : null));
    mockWindows("main");
    const layout = new ToolLayout();
    const { ws } = mountEntities(layout);
    windowKeys(ws);
    const tool = document.querySelector<HTMLElement>('[data-tool="entities"]');
    expect(document.querySelector('[data-tool="entities"] [role="treeitem"]')).toBeNull();
    layout.focus("entities");
    expect(tool?.contains(document.activeElement)).toBe(true);
    pressAt(document.activeElement, { key: "f", code: "KeyF", ctrlKey: true });
    await until(() => tool?.querySelector("input") === document.activeElement);
  });

  it("a_window_with_a_filter_must_name_what_takes_the_focus", () => {
    const layout = new ToolLayout();
    const children = createRawSnippet(() => ({ render: () => "<div></div>" }));
    mountTest(ToolWindow, {
      target: document.body,
      // @ts-expect-error: a filterable window without `focus`
      props: { id: "entities", title: "Entities", layout, filterable: true, children },
    });
    expect(document.querySelector('[data-tool="entities"]')).not.toBeNull();
  });
});
