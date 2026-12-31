// Tool windows in the mode „Window“: the dialogs of Project and Entities, and the content of Problems and Language.

import { afterAll, afterEach, beforeAll, expect, test } from "vitest";
import { type App, startApp } from "../support/app";
import { leaveFocusMode, openEntity, openFromProject, showTool, toolButton, treeRow } from "../support/project";
import { byLabel, byText, choose, chooseBelow, contextMenu, dialogClosed, dismiss, switchTo, switchToShowing, textOf, until, windowsOf } from "../support/ui";

let app: App;
beforeAll(async () => {
  app = await startApp({ project: "acme-mfg" });
});
afterAll(async () => {
  await app?.close();
});
// A dialog or menu one test opened must not block the next (× closes a dialog, a click beside closes a menu).
afterEach(async () => {
  const b = app.browser;
  const dialog = b.$('[role="dialog"]');
  if (await dialog.isExisting()) {
    await dialog.$('button[aria-label="Close"]').click();
    await dialogClosed(b);
  }
  await dismiss(b);
});

/** Puts the tool window `title` into a window of its own (⋮ › Window) and switches to it: to the handle that is new,
 * not one by position, since the driver lists handles in no defined order. */
async function inOwnWindow(b: WebdriverIO.Browser, title: string) {
  await switchTo(b, "main");
  const before = new Set(await windowsOf(b, "tool"));
  await (await toolButton(b, title, `${title} Options`)).click();
  await chooseBelow(b, "tool.viewMode", "Window");
  let added: string | undefined;
  await b.waitUntil(async () => (added = (await windowsOf(b, "tool")).find((handle) => !before.has(handle))) !== undefined, {
    timeout: 15_000,
    timeoutMsg: `no window for ${title}`,
  });
  await b.switchToWindow(added as string);
  await b.$('section[aria-label="' + title + '"]').waitForDisplayed({ timeout: 15_000 });
}

/** The selected row in the tree of the tool window `title`. */
async function selectedRow(b: WebdriverIO.Browser, title: string): Promise<string> {
  const row = b.$(`[role="tree"][aria-label="${title}"] [role="treeitem"][aria-selected="true"]`);
  await row.waitForDisplayed({ timeout: 10_000, timeoutMsg: `no selected row in ${title}` });
  return (await textOf(await row.getElement())).replace(/\s+/g, " ").trim();
}

const dialog = (b: WebdriverIO.Browser, title: string) =>
  b.$(`[role="dialog"][aria-label^="${title}"]`).waitForDisplayed({ timeout: 5_000, timeoutMsg: `no dialog "${title}"` });

test("a_tool_window_that_does_not_start_docks_again_and_can_open_later", async () => {
  const b = app.browser;
  await switchTo(b, "main");
  await showTool(b, "Classes");
  // A tool the page does not know: its window starts and gives up.
  await b.execute(() => {
    const send = window.fetch;
    window.fetch = (input, init) => {
      if (typeof input === "string" && input.endsWith("/open_tool_window") && typeof init?.body === "string") {
        window.fetch = send;
        const request = JSON.parse(init.body);
        request.id = "unknown";
        return send(input, { ...init, body: JSON.stringify(request) });
      }
      return send(input, init);
    };
  });
  await (await toolButton(b, "Classes", "Classes Options")).click();
  await chooseBelow(b, "tool.viewMode", "Window");
  await byText(b, ".balloon", "Classes Stays in the Project Window", 20_000);
  await b.$('section[aria-label="Classes"]').waitForDisplayed({ timeout: 5_000 });
  expect(await windowsOf(b, "tool")).toEqual([]);
});

test("a_tool_window_closed_while_it_is_built_leaves_no_hidden_window", async () => {
  const b = app.browser;
  await switchTo(b, "main");
  // The closing meets the opening at different moments: before, while and after the window is built.
  const failed = await b.execute(async () => {
    const { invoke } = (window as unknown as { __TAURI_INTERNALS__: { invoke: (cmd: string, args: object) => Promise<unknown> } }).__TAURI_INTERNALS__;
    const failures: string[] = [];
    for (const wait of [0, 2, 5, 10, 20, 50, 100, 300]) {
      const opened = invoke("open_tool_window", { id: "classes", title: "Classes", slot: "lt", at: null }).catch((err) => failures.push(JSON.stringify(err)));
      await new Promise((resolve) => setTimeout(resolve, wait));
      await invoke("close_tool_window", { id: "classes" });
      await opened;
      // Taken before the opening, the closing found nothing: the project window closes it again.
      await invoke("close_tool_window", { id: "classes" });
    }
    return failures;
  });
  expect(failed).toEqual([]);
  await until(b, async () => (await windowsOf(b, "tool")).length === 0, "no tool window left");
});

test("a_tool_window_locates_the_active_tab_from_its_start", async () => {
  const b = app.browser;
  /** Another row is selected, then the button leads back to the file of the tab. */
  const locates = async () => {
    await (await treeRow(b, "Project", "README.md")).click();
    await b.waitUntil(async () => (await selectedRow(b, "Project")).includes("README.md"), { timeout: 10_000, timeoutMsg: "the other row is not selected" });
    await (await toolButton(b, "Project", "Locate Current File")).click();
    await b.waitUntil(async () => (await selectedRow(b, "Project")).includes("glossary.md"), { timeout: 10_000, timeoutMsg: "the file of the tab is not selected" });
  };
  await switchTo(b, "main");
  await openFromProject(b, "glossary.md");
  await locates();
  await inOwnWindow(b, "Project");
  await locates();
  // × docks it.
  await b.$('button[aria-label="Close Window"]').click();
  await switchTo(b, "main");
  await b.$('section[aria-label="Project"]').waitForDisplayed({ timeout: 10_000 });
  await until(b, async () => (await windowsOf(b, "tool")).length === 0, "tool window gone");
  await locates();
});

test("a_tab_is_selected_in_a_list_that_has_a_window_of_its_own", async () => {
  const b = app.browser;
  await switchTo(b, "main");
  await openEntity(b, "Classes", "Machine", "Maschine");
  await inOwnWindow(b, "Entities");
  /** „Select in Entities Window“ in the menu of the tab. */
  const select = async () => {
    await switchTo(b, "main");
    await leaveFocusMode(b);
    await (await byLabel(b, "Tab Actions")).click();
    await choose(b, "entity.selectInEntities");
  };
  await select();
  await switchToShowing(b, "tool", 'section[aria-label="Entities"]');
  await b.waitUntil(async () => (await selectedRow(b, "Entities")).includes("Maschine"), { timeout: 10_000, timeoutMsg: "the entity of the tab is not selected" });
  // Hidden, its window opens again and selects it from its start.
  await (await toolButton(b, "Entities", "Entities Options")).click();
  await choose(b, "tool.hide");
  await switchTo(b, "main");
  await until(b, async () => (await windowsOf(b, "tool")).length === 0, "tool window gone");
  await select();
  await switchToShowing(b, "tool", 'section[aria-label="Entities"]');
  await b.waitUntil(async () => (await selectedRow(b, "Entities")).includes("Maschine"), { timeout: 10_000, timeoutMsg: "the entity of the tab is not selected from the start" });
  // × docks it.
  await b.$('button[aria-label="Close Window"]').click();
  await switchTo(b, "main");
  await until(b, async () => (await windowsOf(b, "tool")).length === 0, "tool window gone");
});

test("tool_window_project_new_file_dialog", async () => {
  const b = app.browser;
  await inOwnWindow(b, "Project");
  await (await toolButton(b, "Project", "New…")).click();
  await choose(b, "file.newOntology");
  await dialog(b, "New");
});

/** Switches to the window of the tool window `title`, which it gets first if it has none: a test run alone finds none
 * of an earlier test. */
async function toOwnWindow(b: WebdriverIO.Browser, title: string) {
  for (const handle of await windowsOf(b, "tool")) {
    await b.switchToWindow(handle);
    if (await b.$(`section[aria-label="${title}"]`).isExisting()) return;
  }
  await inOwnWindow(b, title);
}

test("tool_window_project_delete_dialog", async () => {
  const b = app.browser;
  await toOwnWindow(b, "Project");
  await contextMenu(b, await treeRow(b, "Project", "README", "README.md"));
  await choose(b, "tree.delete");
  await dialog(b, "Delete");
});

test("tool_window_entities_new_subclass_dialog", async () => {
  const b = app.browser;
  await inOwnWindow(b, "Classes");
  await contextMenu(b, await treeRow(b, "Classes", "Machine", "Maschine"));
  await choose(b, "entity.newBelow");
  await dialog(b, "New");
});

test("tool_window_problems_shows_problems", async () => {
  const b = app.browser;
  await inOwnWindow(b, "Problems");
  // Problems, not an Entities tree with the title „Problems“.
  await byText(b, 'section[aria-label="Problems"] [role="treeitem"]', "The catalog maps", 5_000);
});

test("tool_window_language_shows_language", async () => {
  const b = app.browser;
  await switchTo(b, "main");
  await inOwnWindow(b, "Language");
  // Language of the ontology in the foreground (its tab list), not an Entities tree with the title „Language“.
  await b.$('section[aria-label="Language"] [role="tablist"][aria-label^="Language of"]').waitForDisplayed({ timeout: 5_000 });
});
