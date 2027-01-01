// The windows with real keys: which menus and parts the keyboard reaches, and what a screen reader is told of the place
// it is at. The dialogs have their own (`lib/shell/dialogs.scene.ts`).

import { expect, test } from "vitest";
import { page, userEvent } from "vitest/browser";
import App from "./App.svelte";
import type { Diagnostic } from "./lib/api/bindings";
import EditorPage from "./editor/EditorPage.svelte";
import { uiSettings } from "./lib/settings.svelte";
import { msg, t } from "./lib/i18n/i18n.svelte";
import ContextPopup from "./lib/popup/ContextPopup.svelte";
import { Hover } from "./lib/popup/hover.svelte";
import { ToolLayout } from "./lib/tools/layout.svelte";
import ProblemsTool from "./lib/tools/ProblemsTool.svelte";
import { coreMock, LOOKS, MFG, mockApp, mounted, projectInfo, settled, until } from "./lib/scene";
import { Workspace } from "./lib/shell/workspace.svelte";
import EditorArea from "./lib/shell/EditorArea.svelte";
import SourceEditor from "./lib/source/SourceEditor.svelte";
import { addDrafts } from "./lib/source/drafts";

const focused = () => document.activeElement as HTMLElement;
const menu = () => document.querySelector<HTMLElement>(".menu-pop");
const actions = () => [...document.querySelectorAll<HTMLElement>(".menu-pop [data-action]")].map((entry) => entry.dataset.action);
const labelled = (label: string) => document.querySelector<HTMLElement>(`[aria-label="${label}"]`)!;
const press = async (keys: string) => {
  await userEvent.keyboard(keys);
  await settled();
};

async function inProjectWindow(run: () => Promise<void>, answer = coreMock) {
  mockApp(LOOKS[0], answer);
  await mounted(App, {}, async () => {
    await until(() => document.querySelectorAll('[role="tree"][aria-label="Entities"] [role="treeitem"]').length > 1, "the entity tree");
    await until(() => document.querySelectorAll('[role="tree"][aria-label="Project"] [role="treeitem"]').length > 1, "the file tree");
    await until(() => document.querySelectorAll('[data-section], .editor [role="treeitem"]').length > 5, "the view");
    await settled();
    await run();
  });
}

/** The view of an entity in an editor window. */
async function inEditorWindow(run: () => Promise<void>) {
  const part = { target: { type: "Entity", iri: `${MFG}Machine`, name: "Machine", kind: "Class" }, mode: "editor", unsaved: null, view: null };
  mockApp(
    LOOKS[0],
    (cmd, args) => {
      if (cmd === "claim_tab_drop") return 10_000;
      if (cmd === "answer_tab_drop") return true;
      if (cmd === "editor_startup") return { owner: "main", drop_id: 1, part: null, tabs: [part] };
      return coreMock(cmd, args);
    },
    "editor-1",
  );
  await mounted(EditorPage, {}, async () => {
    await until(() => document.querySelectorAll('[role="tree"] [role="treeitem"]').length > 3, "the rows");
    await settled();
    await run();
  });
}

/** Tab from `from` to the first element `wanted` holds of; fails if none comes in more than a round through the page. */
async function tabTo(from: HTMLElement, wanted: (element: HTMLElement) => boolean, what: string) {
  from.focus();
  for (let steps = 0; steps < 120; steps++) {
    await userEvent.keyboard("{Tab}");
    if (wanted(focused())) return;
  }
  throw new Error(`Tab does not reach ${what}`);
}

test("the_menus_of_buttons_open_with_enter_and_close_with_escape", async () => {
  await inProjectWindow(async () => {
    for (const name of ["Main Menu", "Switch Project", "Entities Options", "Project Options", "Problems Options", "Tab Actions", "New…"]) {
      const button = labelled(name) ?? document.querySelector<HTMLElement>(`[title="${name}"]`)!;
      button.focus();
      await press("{Enter}");
      expect(menu(), name).not.toBeNull();
      expect(menu()!.contains(focused()), `${name}: the first entry has the focus`).toBe(true);
      await press("{Escape}");
      expect(menu(), name).toBeNull();
      expect(focused(), name).toBe(button);
    }
  });
});

test("the_menus_of_the_trees_open_with_a_key", async () => {
  await inProjectWindow(async () => {
    for (const [tree, wanted] of [["Entities", ["entity.newOfKind", "tree.copyIris"]], ["Project", ["file.reveal"]]] as const) {
      document.querySelector<HTMLElement>(`[role="tree"][aria-label="${tree}"]`)!.focus();
      const seen = new Set<string | undefined>();
      for (let row = 0; row < 5; row++) {
        await press("{ArrowDown}{Shift>}{F10}{/Shift}");
        actions().forEach((action) => seen.add(action));
        expect(menu()?.contains(focused()), `${tree}: the first entry has the focus`).toBe(true);
        await press("{Escape}");
        expect(menu(), tree).toBeNull();
        // Opens a branch, whose rows come next.
        await press("{ArrowRight}");
      }
      for (const action of wanted) expect([...seen], tree).toContain(action);
    }
  });
});

test("every_row_of_a_view_shows_its_menu_with_a_key", async () => {
  await inProjectWindow(async () => {
    await tabTo(labelled("Tab Actions"), (element) => element.closest('.editor [role="treeitem"]') !== null, "a row of the view");
    const seen = new Set<string | undefined>();
    for (let last: HTMLElement | null = null; focused() !== last; ) {
      await press("{Shift>}{F10}{/Shift}");
      expect(menu()?.contains(focused()), "the first entry has the focus").toBe(true);
      actions().forEach((action) => seen.add(action));
      await press("{Escape}");
      last = focused();
      await press("{ArrowDown}");
    }
    for (const action of ["row.edit", "iri.pin", "import.showPaths", "catalog.open", "prefix.copyName", "section.add", "view.rowOrder", "view.wideTables"]) expect([...seen]).toContain(action);
  });
});

test("the_menu_of_a_tab_opened_with_a_key_takes_the_focus", async () => {
  await inProjectWindow(async () => {
    const tab = document.querySelector<HTMLElement>('[role="tab"]')!;
    tab.focus();
    await press("{Shift>}{F10}{/Shift}");
    expect(actions()).toContain("tab.closeOthers");
    expect(document.querySelectorAll(".menu-pop").length).toBe(1);
    expect(menu()!.contains(focused()), "the menu of the tab has the focus").toBe(true);
    await press("{ArrowDown}{Escape}");
    expect(menu()).toBeNull();
    expect(focused()).toBe(tab);
  });
});

test("tab_stays_in_an_open_menu_or_closes_it", async () => {
  await inProjectWindow(async () => {
    labelled("Main Menu").focus();
    await press("{Enter}");
    for (let steps = 0; steps < 12; steps++) {
      await press("{Tab}");
      expect(menu() === null || menu()!.contains(focused()), "an open menu without the focus").toBe(true);
    }
    // Opened with the pointer, the focus is still on the button; a list of its own is a menu too.
    for (const button of [labelled("Main Menu"), document.querySelector<HTMLElement>(".curo")!]) {
      button.focus();
      button.dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 1 }));
      await settled();
      expect(document.querySelector('[role="menu"]')).not.toBeNull();
      await press("{Tab}");
      expect(document.querySelector('[role="menu"]')).toBeNull();
      expect(focused()).toBe(button);
    }
  });
});

/** Goes through the rows of the view with ↓ and through the parts of each with →; `at` is told of every part. */
async function throughParts(at: (part: HTMLElement, row: HTMLElement) => void | Promise<void> = () => {}): Promise<Set<HTMLElement>> {
  await tabTo(labelled("Tab Actions"), (element) => element.matches('.editor [role="treeitem"]'), "a row of the view");
  const reached = new Set<HTMLElement>();
  for (let last: HTMLElement | null = null; focused() !== last; await press("{ArrowDown}")) {
    const row = (last = focused());
    await userEvent.keyboard("{ArrowRight}");
    for (let before: HTMLElement = row; focused() !== before; await userEvent.keyboard("{ArrowRight}")) {
      before = focused();
      expect(row.contains(before), "→ stays in the row").toBe(true);
      reached.add(before);
      await at(before, row);
      expect(focused(), "the focus is still there").toBe(before);
    }
    for (let steps = 0; focused() !== row && steps < 40; steps++) await userEvent.keyboard("{ArrowLeft}");
    expect(focused(), "← leads back to the row").toBe(row);
  }
  return reached;
}

/** The time for a walk through all parts of a view with real keys: many times what it takes alone, as it slows with the
 *  load of the machine, and one that is cut off goes on pressing keys in the next test. */
const LONG = 60_000;

for (const [name, inWindow] of [["project_window", inProjectWindow], ["editor_window", inEditorWindow]] as const) {
  test(`every_reference_path_and_button_of_a_view_is_reached_with_the_keyboard: ${name}`, async () => {
    await inWindow(async () => {
      const seen = new Set<string | undefined>();
      const reached = await throughParts(async (part) => {
        if (!part.matches("[data-ref], [data-menu]") || part.matches("button")) return;
        await press("{Shift>}{F10}{/Shift}");
        expect(menu()?.contains(focused()), "the first entry has the focus").toBe(true);
        actions().forEach((action) => seen.add(action));
        await press("{Escape}");
      });
      const missed = [...document.querySelectorAll<HTMLElement>(".editor .cell :is(button:not(:disabled, .sec-t, .grp-t, .none-add), .ref[data-ref], .ref[data-doc], .ref[data-href], [data-menu])")].filter(
        (part) => part.checkVisibility() && !reached.has(part),
      );
      expect(missed.map((part) => part.getAttribute("aria-label") ?? part.textContent)).toEqual([]);
      for (const action of name === "project_window" ? ["file.copyRelativePath"] : ["reference.open", "reference.copyShortName"]) expect([...seen]).toContain(action);
    });
  }, LONG);

  test(`a_row_whose_text_enter_edits_says_so: ${name}`, async () => {
    await inWindow(async () => {
      const keys = [...document.querySelectorAll<HTMLElement>('.editor .cell[role="treeitem"][data-focus]')].map((row) => row.dataset.focus!);
      const wrong: string[] = [];
      let edited = 0;
      for (const key of keys) {
        const row = () => document.querySelector<HTMLElement>(`.editor [data-focus="${CSS.escape(key)}"]`);
        // Folded away by the one before.
        if (!row()) continue;
        row()!.focus();
        const says = row()!.getAttribute("aria-keyshortcuts") === "Enter";
        await press("{Enter}");
        const edits = row()?.querySelector("[contenteditable]") != null;
        if (edits) edited++;
        if (says !== edits) wrong.push(`${key}: ${says ? "says" : "does not say"} so`);
        await press(edits ? "{Escape}" : "{Enter}");
      }
      expect(edited).toBeGreaterThan(1);
      expect(wrong).toEqual([]);
    });
  }, LONG);

  test(`a_row_of_a_view_is_one_stop_of_tab: ${name}`, async () => {
    await inWindow(async () => {
      const rows = [...document.querySelectorAll<HTMLElement>(".editor .cell[data-focus]")];
      expect(rows.length).toBeGreaterThan(5);
      // The edges of the columns take the arrow keys themselves.
      const stops = (row: HTMLElement) => [row, ...row.querySelectorAll<HTMLElement>("*")].filter((part) => part.tabIndex >= 0 && part.checkVisibility());
      expect(rows.filter((row) => stops(row).length !== 1).map((row) => row.textContent)).toEqual([]);
      // While a text is edited, Tab leads to the buttons beside it.
      const field = document.querySelector<HTMLElement>('.editor .cell[data-focus]:has(button) .fb.hov')!;
      const row = field.closest<HTMLElement>(".cell")!;
      field.click();
      await until(() => row.querySelector("[contenteditable]") !== null, "the field");
      await settled();
      expect([...row.querySelectorAll("button")].map((button) => button.tabIndex)).not.toContain(-1);
      await press("{Escape}");
      expect(stops(row)).toEqual([row]);
    });
  });
}

test("enter_opens_the_reference_that_has_the_focus", async () => {
  await inEditorWindow(async () => {
    const opened: string[] = [];
    // As the pointer with Ctrl does.
    window.addEventListener("click", (event) => {
      const part = (event.target as HTMLElement).closest<HTMLElement>("[data-ref]");
      if (part && event.ctrlKey) opened.push(part.dataset.ref!);
      event.stopImmediatePropagation();
    }, { capture: true, once: true });
    let wanted: string | undefined;
    await throughParts(async (part) => {
      if (wanted !== undefined || !part.matches("span[data-ref]")) return;
      wanted = part.dataset.ref!;
      await press("{Enter}");
    });
    expect(wanted).toBeDefined();
    expect(opened).toEqual([wanted]);
  });
});

test("the_columns_of_a_table_change_their_width_with_the_keyboard", async () => {
  await inProjectWindow(async () => {
    await tabTo(labelled("Tab Actions"), (element) => element.matches('.editor [role="separator"]'), "the edge of a column");
    const splitter = focused();
    await resizes(() => splitter.parentElement!.offsetWidth, "ArrowRight", "ArrowLeft");
    expect(focused()).toBe(splitter);
  });
});

/** The keys on the splitter with the focus: it says its new size, `size` the one of what it changes, and Enter gives the
 *  first one back. */
async function resizes(size: () => number, bigger: string, smaller: string) {
  const said = () => Number(focused().getAttribute("aria-valuenow"));
  const [before, now] = [size(), said()];
  await press(`{${bigger}}{${bigger}}`);
  expect(size()).toBeGreaterThan(before);
  expect(said()).toBeGreaterThan(now);
  await press(`{${smaller}}{${smaller}}{${smaller}}`);
  expect(size()).toBeLessThan(before);
  await press("{Enter}");
  expect(size()).toBeCloseTo(before, 0);
  expect(said()).toBe(now);
}

/** The dividers of the window, which change the sizes beside them. */
const dividers = (within: string) => [...document.querySelectorAll<HTMLElement>(`${within} [role="separator"][title="${t("drag-to-resize")}"]`)];

test("the_tool_windows_change_their_size_with_the_keyboard", async () => {
  await inProjectWindow(async () => {
    const found = dividers("body");
    expect(found.length, "dividers").toBeGreaterThan(0);
    await tabTo(labelled("Main Menu"), (element) => found.includes(element), "a divider beside a tool window");
    // The first is the one between the two tool windows at the left.
    const above = focused().previousElementSibling as HTMLElement;
    await resizes(() => above.offsetHeight, "ArrowDown", "ArrowUp");
  });
});

test("a_tool_area_grows_only_as_far_as_the_editor_keeps_its_room", async () => {
  await inProjectWindow(async () => {
    const editor = () => document.querySelector<HTMLElement>(".center .ed")!;
    for (const [name, bigger, size] of [["Left Tool Windows", "ArrowRight", () => editor().offsetWidth], ["Bottom Tool Windows", "ArrowUp", () => editor().offsetHeight]] as const) {
      const splitter = labelled(`Resize ${name}`);
      splitter.focus();
      await press(`{Shift>}${`{${bigger}}`.repeat(40)}{/Shift}`);
      expect(size(), name).toBeGreaterThanOrEqual(100);
      expect(Number(splitter.getAttribute("aria-valuenow")), name).toBe(Number(splitter.getAttribute("aria-valuemax")));
      await press("{Enter}");
    }
  });
});

test("a_tool_area_made_narrower_gives_its_room_to_the_editor_and_gets_it_back", async () => {
  const [width, height] = [window.innerWidth, window.innerHeight];
  await inProjectWindow(async () => {
    try {
      document.querySelector<HTMLElement>('[data-tool-button="notifications"]')!.click();
      await settled();
      labelled("Resize Right Tool Windows").focus();
      await press(`{Shift>}${"{ArrowLeft}".repeat(8)}{/Shift}`);
      await page.viewport(900, height);
      await settled();
      const sizes = () => ["Left", "Right"].map((side) => Number(labelled(`Resize ${side} Tool Windows`).getAttribute("aria-valuenow")));
      const editor = () => document.querySelector<HTMLElement>(".center .ed")!.offsetWidth;
      const [[left, right], room] = [sizes(), editor()];
      labelled("Resize Left Tool Windows").focus();
      await press("{ArrowLeft}{ArrowLeft}");
      expect(sizes()).toEqual([left - 20, right]);
      expect(editor()).toBe(room + 20);
      await press("{ArrowRight}{ArrowRight}");
      expect(sizes()).toEqual([left, right]);
    } finally {
      await page.viewport(width, height);
    }
  });
});

test("the_caret_of_a_field_in_a_table_that_moves_sideways_stays_in_sight", async () => {
  const before = uiSettings.current;
  await inProjectWindow(async () => {
    uiSettings.current = { ...uiSettings.current!, wideTables: "Scroll" };
    document.getElementById("app")!.style.width = "700px";
    await settled();
    // The column of the namespaces, wider than the view.
    const splitters = [...document.querySelectorAll<HTMLElement>('[data-table="prefixes"].th [role="separator"]')];
    splitters[1].focus();
    await press(`{Shift>}${"{ArrowRight}".repeat(6)}{/Shift}`);
    const field = document.querySelector<HTMLElement>(`[aria-label^="Prefix "] .cellf:nth-child(3) .fb.hov`)!;
    field.click();
    await until(() => document.querySelector(".fb.ed") !== null, "the field");
    await settled();
    const box = document.querySelector<HTMLElement>(".fb.ed")!;
    const clip = box.closest(".tclip")!;
    const caret = () => {
      const selection = window.getSelection()!;
      const range = document.createRange();
      range.setStart(selection.focusNode!, selection.focusOffset);
      const [at, within] = [range.getBoundingClientRect(), clip.getBoundingClientRect()];
      return at.left >= within.left - 1 && at.right <= within.right + 1;
    };
    await press("{End}");
    await userEvent.keyboard("x".repeat(60));
    await settled();
    expect(box.offsetWidth, "wider than the row").toBeGreaterThan(clip.clientWidth);
    expect(caret(), "after typing").toBe(true);
    await press("{Home}");
    expect(caret(), "at the start").toBe(true);
    await press("{End}");
    expect(caret(), "at the end").toBe(true);
    await press("{Escape}");
  });
  uiSettings.current = before;
});

test("an_unpinned_tool_window_stays_while_the_focus_is_on_its_divider", async () => {
  await inProjectWindow(async () => {
    labelled("Entities Options").click();
    await settled();
    document.querySelector<HTMLElement>('.menu-pop [data-action="tool.viewMode"]')!.click();
    await settled();
    [...document.querySelectorAll<HTMLElement>(".menu-pop .mi")].find((entry) => entry.textContent?.includes("Dock Unpinned"))!.click();
    await settled();
    const tool = () => document.querySelector('[data-tool="entities"]');
    const left = async () => {
      await new Promise((resolve) => setTimeout(resolve, 50));
      await settled();
    };
    document.querySelector<HTMLElement>('[role="tree"][aria-label="Entities"]')!.focus();
    labelled("Resize Left Tool Windows").focus();
    await left();
    expect(tool()).not.toBeNull();
    // From there it is left as from its content.
    labelled("Tab Actions").focus();
    await left();
    expect(tool()).toBeNull();
  });
});

test("dragging_a_divider_leaves_the_focus_where_it_was", async () => {
  await inProjectWindow(async () => {
    const button = labelled("Tab Actions");
    button.focus();
    const splitter = labelled("Resize Left Tool Windows");
    let pressed = false;
    splitter.addEventListener("pointerdown", () => (pressed = true));
    await userEvent.click(splitter);
    await settled();
    expect(pressed).toBe(true);
    expect(focused()).toBe(button);
  });
  // Nor does the pointer stay for the next scene.
  await inProjectWindow(async () => {
    expect(labelled("Resize Left Tool Windows").matches(":hover")).toBe(false);
  });
});

test.each([
  ["Scroll", 760],
  ["Wrap", 640],
] as const)("the_focus_in_a_table_that_moves_sideways_comes_into_sight: %s", async (wideTables, width) => {
  const before = uiSettings.current;
  await inProjectWindow(async () => {
    uiSettings.current = { ...uiSettings.current!, wideTables };
    document.getElementById("app")!.style.width = `${width}px`;
    await settled();
    const rows = [...document.querySelectorAll<HTMLElement>(".editor .tclip")];
    const hidden: string[] = [];
    let moved = 0;
    for (const row of rows) {
      for (const target of row.querySelectorAll<HTMLElement>('button:not(:disabled), [role="separator"], [tabindex="0"]')) {
        const out = () => {
          const [box, at] = [row.getBoundingClientRect(), target.getBoundingClientRect()];
          return at.left < box.left - 1 || (at.width <= box.width && at.right > box.right + 1);
        };
        // An invisible one, e.g. shown on hover, takes no focus.
        labelled("Tab Actions").focus();
        const was = out();
        // The last way in was a key, so the browser shows this focus.
        await userEvent.keyboard("{Shift}");
        target.focus();
        await settled();
        if (focused() !== target) continue;
        if (was) moved++;
        if (out()) hidden.push(target.getAttribute("aria-label") ?? target.outerHTML);
      }
    }
    expect(moved, "targets that were out of sight").toBeGreaterThan(0);
    expect(hidden).toEqual([]);
    // A column made wider keeps its splitter in sight.
    const splitter = rows[0].querySelector<HTMLElement>('[role="separator"]') ?? document.querySelector<HTMLElement>('.editor .tclip [role="separator"]')!;
    splitter.focus();
    await press(`{Shift>}${"{ArrowRight}".repeat(12)}{/Shift}`);
    const box = splitter.closest(".tclip")!.getBoundingClientRect();
    expect(splitter.getBoundingClientRect().right).toBeLessThanOrEqual(box.right + 1);
    await press("{Enter}");
  });
  uiSettings.current = before;
});

test("the_keys_of_a_hidden_button_are_told_with_its_entry", async () => {
  await inProjectWindow(async () => {
    expect(document.querySelector('.etab [role="tab"]')?.getAttribute("aria-keyshortcuts")).toBe("Delete");
  });
});

test("editors_side_by_side_change_their_size_with_the_keyboard", async () => {
  await inProjectWindow(async () => {
    labelled("Tab Actions").click();
    await settled();
    document.querySelector<HTMLElement>('[data-action="tab.splitRight"]')!.click();
    await until(() => document.querySelectorAll('[role="tablist"]').length > 1, "two groups");
    await settled();
    const found = dividers(".split");
    expect(found.length, "dividers").toBe(1);
    await tabTo(labelled("Main Menu"), (element) => found.includes(element), "the divider of the editors");
    const first = focused().previousElementSibling as HTMLElement;
    await resizes(() => first.offsetWidth, "ArrowRight", "ArrowLeft");
  });
});

for (const tree of ["Entities", "Project"]) {
  test(`the_chosen_row_of_a_tree_is_told_to_screen_readers: ${tree}`, async () => {
    await inProjectWindow(async () => {
      const element = document.querySelector<HTMLElement>(`[role="tree"][aria-label="${tree}"]`)!;
      element.focus();
      await press("{ArrowDown}{ArrowDown}");
      const chosen = element.querySelector('[aria-selected="true"]');
      expect(chosen).not.toBeNull();
      const told = focused() === chosen || (chosen!.id !== "" && focused().getAttribute("aria-activedescendant") === chosen!.id);
      expect(told, "the tree has the focus and names no row").toBe(true);
    });
  });
}

test("a_tree_names_its_chosen_row_also_when_it_is_scrolled_away", async () => {
  await inProjectWindow(async () => {
    const element = document.querySelector<HTMLElement>('[role="tree"][aria-label="Entities"]')!;
    element.focus();
    await press("{ArrowDown}");
    const id = element.getAttribute("aria-activedescendant");
    element.querySelector<HTMLElement>(".space")!.style.height = "5000px";
    element.scrollTop = 3000;
    await settled();
    expect(element.getAttribute("aria-activedescendant")).toBe(id);
    expect(document.getElementById(id!)?.getAttribute("aria-selected")).toBe("true");
    element.scrollTop = 0;
  });
});

test("the_rows_of_a_view_say_how_deep_they_stand", async () => {
  await inProjectWindow(async () => {
    const level = (selector: string) => document.querySelector(`.editor .cell:has(${selector})`)?.getAttribute("aria-level");
    expect(level(".sec-h")).toBe("1");
    expect(level(".grp-h")).toBe("2");
    expect([...document.querySelectorAll('.editor [role="treeitem"]')].filter((row) => !row.hasAttribute("aria-level"))).toEqual([]);
  });
});

test("switches_in_the_menu_of_the_eye_keep_the_focus_and_escape_goes_back_to_it", async () => {
  mockApp(LOOKS[0], coreMock);
  const ws = new Workspace();
  ws.project = projectInfo();
  await mounted(ProblemsTool, { ws, layout: new ToolLayout() }, async () => {
    const eye = () => labelled(t("problems-view"));
    await until(() => eye() !== null, "the eye");
    eye().focus();
    await press("{Enter}");
    // First the order of the list: one of several, which a screen reader tells from switches.
    expect(focused().textContent).toContain(t("problems-group-by"));
    expect(focused().getAttribute("aria-haspopup")).toBe("menu");
    await press("{ArrowRight}");
    const orders = [...document.querySelectorAll(`.menu-pop[aria-label="${t("problems-group-by")}"] .mi`)];
    expect(orders.map((entry) => [entry.getAttribute("role"), entry.getAttribute("aria-checked")])).toEqual([
      ["menuitemradio", "true"],
      ["menuitemradio", "false"],
      ["menuitemradio", "false"],
    ]);
    expect(focused()).toBe(orders[0]);
    await press("{ArrowLeft}");
    expect(focused().textContent).toContain(t("problems-group-by"));
    await press("{ArrowDown}");
    const first = focused();
    expect(first.textContent).toContain(t("problems-errors"));
    expect(first.getAttribute("role")).toBe("menuitemcheckbox");
    await press("{Enter}");
    expect(focused()).toBe(first);
    expect(first.getAttribute("aria-checked")).toBe("false");
    await press("{ArrowDown}");
    expect(focused().textContent).toContain(t("problems-warnings"));
    await press("{Escape}");
    expect(menu()).toBeNull();
    expect(focused()).toBe(eye());
  });
  ws.stop();
});

test("a_button_that_opens_a_menu_says_so", async () => {
  await inProjectWindow(async () => {
    const silent: string[] = [];
    for (const button of document.querySelectorAll<HTMLElement>("[data-menu-button], .wid, .curo, [aria-label='Tab Actions']")) {
      if (button.getAttribute("aria-haspopup") !== "menu") silent.push(button.getAttribute("aria-label") ?? button.title);
    }
    expect(silent, "without aria-haspopup").toEqual([]);
  });
});

/** The button that declares the entity of a view in another ontology, with the focus. */
function declareButton(): HTMLElement {
  const button = labelled(t("view-declare"));
  button.focus();
  return button;
}

test("a_button_of_a_view_that_opens_a_menu_says_so", async () => {
  await inEditorWindow(async () => {
    const button = declareButton();
    button.click();
    await settled();
    expect(menu()?.getAttribute("aria-label")).toBe(t("view-declare-in"));
    await press("{Escape}");
    expect(button.getAttribute("aria-haspopup"), "told: Declare").toBe("menu");
  });
});

/** The names of the buttons of the view that Enter does not press: something else takes the key; `skipped` are those
 *  that were there at the start and not when their turn came. The titles of sections and groups fold by the key itself.
 *  From the last one up: a button whose key folds its group takes the rows below it along. */
async function deafButtons(): Promise<{ deaf: string[]; skipped: string[] }> {
  const pressed = new Set<EventTarget>();
  // Only whether the press arrives counts, not what it does.
  const listen = (event: MouseEvent) => {
    const button = (event.target as Element).closest("button");
    if (button) pressed.add(button);
    event.preventDefault();
    event.stopImmediatePropagation();
  };
  const nameOf = (button: HTMLElement) => (button.getAttribute("aria-label") ?? button.textContent ?? "").replace(/\s+/g, " ").trim();
  const buttons = () =>
    [...document.querySelectorAll<HTMLButtonElement>(".editor .viewport button:not(:disabled, .sec-t, .grp-t)")].filter((button) => button.checkVisibility());
  window.addEventListener("click", listen, true);
  const deaf = new Set<string>();
  const skipped: string[] = [];
  try {
    const names = new Set(buttons().map(nameOf).reverse());
    expect(names.size, "buttons").toBeGreaterThan(3);
    for (const name of names) {
      // The focus scrolls, and rows out of sight are not drawn.
      document.querySelector(".editor .viewport")!.scrollTop = 0;
      await settled();
      const button = buttons().find((button) => nameOf(button) === name);
      if (!button) {
        skipped.push(name);
        continue;
      }
      button.focus();
      await userEvent.keyboard("{Enter}");
      if (!pressed.has(button)) deaf.add(name);
      await userEvent.keyboard("{Escape}");
      await settled();
    }
  } finally {
    window.removeEventListener("click", listen, true);
  }
  return { deaf: [...deaf].sort(), skipped: skipped.sort() };
}

test("enter_presses_the_button_that_has_the_focus", async () => {
  await inEditorWindow(async () => {
    const { deaf, skipped } = await deafButtons();
    expect(skipped, "skipped").toEqual([]);
    expect(deaf, "not pressed").toEqual([]);
  });
  await inProjectWindow(async () => {
    await until(() => document.querySelector('.editor [aria-label="Delete Prefix"]') !== null, "the rows of the prefixes");
    await settled();
    const { deaf, skipped } = await deafButtons();
    expect(skipped, "skipped").toEqual([]);
    expect(deaf, "not pressed").toEqual([]);
  });
});

test("a_menu_opened_with_a_key_stands_at_its_button_and_has_the_focus", async () => {
  await inEditorWindow(async () => {
    const button = declareButton();
    await press(" ");
    const [at, of] = [menu()!.getBoundingClientRect(), button.getBoundingClientRect()];
    expect(Math.abs(at.left - of.left) < 40 && Math.abs(at.top - of.bottom) < 40, "beside the button").toBe(true);
    expect(menu()!.contains(focused()), "the focus is in the menu").toBe(true);
  });
});

const PROBLEM: Diagnostic = { id: "d1", rule: "prefix.unused", severity: "Warning", locations: [], message: msg("problem-prefix-unused", { prefix: { type: "Code", value: "prov:" } }), detail: null, related: [], fixes: [], suppressible: true };

/** The pinned popup of a problem with the menu of the pencil open; `closed` tells whether it closed. */
async function suppressing(run: (closed: () => boolean) => Promise<void>) {
  mockApp(LOOKS[0], (cmd, args) => (cmd === "diagnostics_by_id" ? [PROBLEM] : coreMock(cmd, args)));
  const ws = new Workspace();
  ws.project = projectInfo();
  const hover = new Hover(() => undefined);
  await mounted(ContextPopup, { hover, ws, revision: 4, tagClass: () => "o-1" }, async () => {
    const anchor = document.createElement("span");
    anchor.textContent = "Element";
    document.body.prepend(anchor);
    hover.pin(anchor, { type: "problem", problems: ["d1"] }, { n: 1, of: 1 });
    await until(() => document.querySelector(".pencil") !== null, "the button");
    document.querySelector<HTMLElement>(".pencil")!.focus();
    await press("{Enter}");
    expect(menu()?.getAttribute("aria-label")).toBe(t("action-configure-rule"));
    await run(() => hover.target === null);
  });
  ws.stop();
}

test("the_pencil_of_a_problem_says_that_it_opens_a_menu", async () => {
  await suppressing(async () => {
    expect(document.querySelector(".pencil")!.getAttribute("aria-haspopup"), "told: the pencil").toBe("menu");
  });
});

test("the_menu_of_the_pencil_moves_with_the_arrows", async () => {
  await suppressing(async () => {
    expect(focused().textContent).toContain(t("action-suppress-here"));
    await press("{ArrowDown}");
    expect(focused().textContent).toContain(t("action-suppress-in-file"));
    const { left, top, width, height } = focused().getBoundingClientRect();
    expect(focused().contains(document.elementFromPoint(left + width / 2, top + height / 2)), "the entry is not covered").toBe(true);
  });
});

test("escape_closes_the_menu_of_the_pencil_alone", async () => {
  await suppressing(async (closed) => {
    await press("{Escape}");
    expect(closed(), "the popup closed").toBe(false);
    expect(menu()).toBeNull();
    expect(focused()).toBe(document.querySelector(".pencil"));
    await press("{Escape}");
    expect(closed(), "the popup closed").toBe(true);
  });
});

test("the_buttons_of_source_not_taken_are_reached_with_tab", async () => {
  mockApp(LOOKS[0], (cmd, args) => {
    if (cmd === "open_source") return { editor: 1, view: { version: 4, partial: false, doc: { id: 3, name: "mfg", path: projectInfo().documents[1].path, editable: true, dirty: false, gone: false }, format: "Turtle", language: "turtle", text: "a\nb\nc\n", editable: true, reason: null } };
    if (cmd === "source_decorations") return { version: 4, doc: 3, highlights: [], folds: [], broken: [], problems: [], provisional: false };
    return coreMock(cmd, args);
  });
  const ws = new Workspace();
  ws.project = projectInfo();
  ws.current = 3;
  ws.openTab({ type: "ontology", doc: 3 });
  const tab = ws.tab(ws.active)!;
  tab.mode = "source";
  await mounted(SourceEditor, { ws, tab }, async () => {
    await until(() => ws.sources.get(tab.id) !== undefined, "the editor");
    ws.sources.get(tab.id)!.dispatch({ effects: addDrafts.of([{ at: 2, text: "x", deleted: "b" }]) });
    await settled();
    expect(document.querySelectorAll(".cm-draft-action").length).toBe(3);
    await tabTo(document.querySelector<HTMLElement>(".cm-content")!, (element) => element.matches(".cm-draft-action"), "the buttons of a draft");
  });
  ws.stop();
});

test("the_message_of_a_refused_prefix_is_not_covered", async () => {
  await inProjectWindow(async () => {
    const field = [...document.querySelectorAll<HTMLElement>(`[aria-label="${t("field-edit", { what: t("prefix-namespace") })}"]`)].find((_, at, all) => at < all.length - 1)!;
    field.scrollIntoView({ block: "center" });
    field.click();
    await until(() => document.querySelector(".fb.ed") !== null, "the field");
    const hint = document.querySelector<HTMLElement>(".edhint")!;
    await settled();
    const { left, top, width, height } = hint.getBoundingClientRect();
    const above = document.elementFromPoint(left + width / 2, top + height / 2);
    expect(hint.contains(above), "on top of the line").toBe(true);
  });
});

// Two problems, and as many as make the list scroll: the browser stops at a scrolling area without stops of its own.
for (const count of [2, 50]) {
  test(`tab_goes_on_from_a_count_of_problems_while_its_list_shows: ${count}`, async () => {
    const all: Diagnostic[] = Array.from({ length: count }, (_, i) => ({ ...PROBLEM, id: `d${i}` }));
    await inProjectWindow(async () => {
      const pills = [...document.querySelectorAll<HTMLElement>(".editor .pp .pill")];
      expect(pills.length).toBeGreaterThan(0);
      pills.at(-1)!.focus();
      await until(() => document.querySelectorAll(".pop .item").length === count, "the list of problems");
      const list = document.querySelector(".pop")!;
      expect(list.scrollHeight > list.clientHeight, "the list scrolls").toBe(count === 50);
      await press("{Tab}");
      expect(focused().getAttribute("aria-label")).toBe("Previous Problem");
      expect(document.querySelector(".pop")).toBeNull();
      await press("{Shift>}{Tab}{/Shift}");
      expect(focused()).toBe(pills.at(-1));
    }, (cmd, args) => {
      if (cmd === "view_problems") {
        const problems = all.map(({ id, rule, severity }) => ({ id, rule, severity, counted: true, anchor: { type: "Entity", iri: `${MFG}Machine`, doc: 1 } }));
        return { revision: 4, partial: false, problems };
      }
      return cmd === "diagnostics_by_id" ? all.filter((d) => (args.ids as string[]).includes(d.id)) : coreMock(cmd, args);
    });
  });
}

test("the_views_of_a_markdown_file_are_reached_and_sized_with_the_keyboard", async () => {
  const lines = Array.from({ length: 80 }, (_, i) => `Line ${i}`);
  mockApp(LOOKS[0], (cmd, args) => {
    if (cmd === "read_file") return { path: args.path, text: lines.join("\n\n"), hash: "saved" };
    if (cmd === "markdown_file") return lines.map((text, i) => ({ type: "Paragraph", gap: 1, runs: [i === 0 ? { type: "Link", text, href: "other.md" } : { type: "Text", text, bold: false, italic: false }] }));
    if (cmd === "markdown_link") return { type: "File", path: "docs/other.md", anchor: null };
    if (cmd === "file_target") return { type: "Text", path: args.path };
    return coreMock(cmd, args);
  });
  const ws = new Workspace();
  ws.project = projectInfo();
  await ws.openFile("docs/notes.md");
  await mounted(EditorArea, { ws }, async () => {
    document.getElementById("app")!.style.cssText = "display: flex; width: 860px; height: 300px";
    await until(() => document.querySelector(".cm-content") !== null, "the text");
    await tabTo(document.querySelector<HTMLElement>('[role="tab"]')!, (element) => element.getAttribute("aria-label") === t("view-both"), "the switch");
    await press("{Enter}");
    await until(() => document.querySelector(".page .doc") !== null, "the rendered view");
    await tabTo(focused(), (element) => element.matches('.file [role="separator"]'), "the divider");
    const text = () => document.querySelector(".cm-editor")!.getBoundingClientRect().width;
    const before = text();
    await press("{ArrowRight}");
    expect(text()).toBeGreaterThan(before);
    await tabTo(focused(), (element) => element.matches(".page"), "the rendered view");
    await userEvent.keyboard("{PageDown}");
    await until(() => document.querySelector(".page")!.scrollTop > 0, "the keys scroll it");
    await tabTo(focused(), (element) => element.matches('.page [role="link"]'), "the link");
    await press("{Enter}");
    await until(() => ws.tab(ws.active)?.title === "other.md", "the file of the link");
  });
  ws.stop();
});
