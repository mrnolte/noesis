// The windows with real keys: which menus and parts the keyboard reaches, and what a screen reader is told of the place
// it is at. The dialogs have their own (`lib/shell/dialogs.scene.ts`).

import { expect, test } from "vitest";
import { userEvent } from "vitest/browser";
import App from "./App.svelte";
import type { Diagnostic } from "./lib/api/bindings";
import { msg } from "./lib/i18n/i18n.svelte";
import ProblemArea from "./lib/problems/ProblemArea.svelte";
import { knownGap } from "./test/known";
import { coreMock, LOOKS, mockApp, mounted, projectInfo, settled, until } from "./lib/scene";
import { Workspace } from "./lib/shell/workspace.svelte";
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

async function inProjectWindow(run: () => Promise<void>) {
  mockApp(LOOKS[0], coreMock);
  await mounted(App, {}, async () => {
    await until(() => document.querySelectorAll('[role="tree"][aria-label="Entities"] [role="treeitem"]').length > 1, "the entity tree");
    await until(() => document.querySelectorAll('[role="tree"][aria-label="Project"] [role="treeitem"]').length > 1, "the file tree");
    await until(() => document.querySelectorAll('[data-section], .editor [role="treeitem"]').length > 5, "the view");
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
    for (const action of ["row.edit", "iri.pin", "import.showPaths", "catalog.open", "prefix.copyName", "section.add", "view.wideTables"]) expect([...seen]).toContain(action);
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
  await knownGap("an open menu without the focus", async () => {
    await inProjectWindow(async () => {
      labelled("Main Menu").focus();
      await press("{Enter}");
      for (let steps = 0; steps < 12; steps++) await userEvent.keyboard("{Tab}");
      await settled();
      expect(menu() === null || menu()!.contains(focused()), "an open menu without the focus").toBe(true);
    });
  });
});

test("references_and_paths_of_a_view_are_reached_with_tab", async () => {
  await knownGap("Tab does not reach a reference or a path", async () => {
    await inProjectWindow(async () => {
      await tabTo(labelled("Tab Actions"), (element) => element.matches(".editor [data-ref], .editor [data-menu]"), "a reference or a path");
    });
  });
});

test("the_columns_of_a_table_change_their_width_with_the_keyboard", async () => {
  await knownGap("Tab does not reach the edge of a column", async () => {
    await inProjectWindow(async () => {
      await tabTo(labelled("Tab Actions"), (element) => element.matches('.editor [role="separator"]'), "the edge of a column");
    });
  });
});

for (const tree of ["Entities", "Project"]) {
  test(`the_chosen_row_of_a_tree_is_told_to_screen_readers: ${tree}`, async () => {
    await knownGap("the tree has the focus and names no row", async () => {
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
  });
}

test("a_button_that_opens_a_menu_says_so", async () => {
  await knownGap("without aria-haspopup: expected [ 'Main Menu', 'Switch Project', …(3) ]", async () => {
    await inProjectWindow(async () => {
      const silent: string[] = [];
      for (const button of document.querySelectorAll<HTMLElement>("[data-menu-button], .wid, .curo, [aria-label='Tab Actions']")) {
        if (button.getAttribute("aria-haspopup") !== "menu") silent.push(button.getAttribute("aria-label") ?? button.title);
      }
      expect(silent, "without aria-haspopup").toEqual([]);
    });
  });
});

const PROBLEM: Diagnostic = { id: "d1", rule: "prefix.unused", severity: "Warning", locations: [], message: msg("problem-prefix-unused", { prefix: { type: "Code", value: "prov:" } }), detail: null, related: [], fixes: [], suppressible: true };

/** The problems of the pinned popup with the menu Suppress open; `closed` counts how often it asked to close. */
async function suppressing(run: (closed: () => number) => Promise<void>) {
  mockApp(LOOKS[0], (cmd, args) => (cmd === "diagnostics_by_id" ? [PROBLEM] : coreMock(cmd, args)));
  const ws = new Workspace();
  ws.project = projectInfo();
  let closed = 0;
  await mounted(ProblemArea, { ws, ids: ["d1"], revision: 4, pinned: true, position: { n: 1, of: 1 }, onclose: () => void closed++ }, async () => {
    await until(() => document.querySelector(".sbtn") !== null, "the button");
    document.querySelector<HTMLElement>(".sbtn")!.focus();
    await press("{Enter}");
    expect(document.querySelector(".smenu")).not.toBeNull();
    await run(() => closed);
  });
  ws.stop();
}

test("the_menu_suppress_moves_with_the_arrows", async () => {
  await knownGap("an entry has the focus", async () => {
    await suppressing(async () => {
      await press("{ArrowDown}");
      expect(focused().closest(".smenu"), "an entry has the focus").not.toBeNull();
    });
  });
});

test("escape_closes_the_menu_suppress_alone", async () => {
  await knownGap("how often the popup closed: expected 1", async () => {
    await suppressing(async (closed) => {
      await press("{Escape}");
      expect(closed(), "how often the popup closed").toBe(0);
      expect(document.querySelector(".smenu")).toBeNull();
    });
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
