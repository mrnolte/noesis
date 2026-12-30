// „Close Project“ of an app that started with a project, so that no welcome window is there yet: the welcome window
// comes, opens projects again and closes. An app that hangs answers nothing, so every step has a time limit of its own,
// shorter than that of the test: the app is closed in any case.

import { readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "vitest";
import { type App, appProcesses, withApp, within } from "../support/app";
import { leaveFocusMode, openFromProject, toolButton } from "../support/project";
import { actionItem, byLabel, byText, choose, chooseBelow, chooseIn, clickLast, dialogClosed, dismiss, fileHolds, Key, mainMenu, menuItem, shortcut, switchTo, type, until, windowsOf } from "../support/ui";

const LIMIT = 100_000;
const TREE = '[role="tree"][aria-label="Project"]';

/** One step of a flow, which fails by name when the app does not answer. */
async function step<T>(what: string, ms: number, does: () => Promise<T>): Promise<T> {
  try {
    return await within(ms, does());
  } catch (err) {
    throw new Error(`${what}: ${String(err)}`, { cause: err });
  }
}

/** „Close Project“ in the project switcher of the title bar. */
async function closeFromSwitcher(b: WebdriverIO.Browser) {
  const button = b.$('button[title="Switch Project"], button[data-tip="Switch Project"]');
  await button.waitForDisplayed({ timeout: 10_000, timeoutMsg: "no project switcher" });
  await button.click();
  await choose(b, "file.closeProject");
}

/** The welcome window, the only one, shows, and `left` project windows are left. */
async function welcomeWith(b: WebdriverIO.Browser, left: number) {
  await step("the welcome window shows", 25_000, async () => {
    await switchTo(b, "welcome", { ms: 20_000 });
    await b.$('[role="dialog"][aria-label="Welcome"]').waitForDisplayed({ timeout: 20_000 });
    await until(b, () => b.execute(() => document.visibilityState === "visible"), "the welcome window is visible", 10_000);
  });
  await step("the project window goes", 15_000, () =>
    until(b, async () => (await windowsOf(b, "main")).length === left, `${left} project windows`, 12_000),
  );
  expect(await windowsOf(b, "welcome")).toHaveLength(1);
}

/** Opens the recent project `name` from the welcome window. */
async function openFromWelcome(b: WebdriverIO.Browser, name: string) {
  await step(`${name} opens from the welcome window`, 30_000, async () => {
    await (await byText(b, '[role="list"] [role="listitem"] button', name, 10_000)).click();
    await switchTo(b, "main", { ms: 15_000 });
    await b.$(TREE).waitForDisplayed({ timeout: 15_000 });
  });
}

/** × of the window showing; the app ends with it. */
async function closeLast(app: App) {
  const b = app.browser;
  await step("the last window closes", 10_000, async () => clickLast(b, await (await byLabel(b, "Close Window", undefined, 5_000)).getElement()));
  await ended(app);
}

async function closeWindow(b: WebdriverIO.Browser) {
  await step("the window closes", 10_000, async () => (await byLabel(b, "Close Window", undefined, 5_000)).click());
}

/** The app has ended. */
async function ended(app: App) {
  await expect.poll(() => appProcesses(app), { timeout: 15_000, interval: 500 }).toEqual([]);
}

/** Opens the recent project in a second window beside `first`, and waits until it shows its files: a project window that
 *  is ready takes the place of the welcome window, also of one that came meanwhile. */
async function openRecentBeside(b: WebdriverIO.Browser, first: string) {
  await mainMenu(b, "File", "file.recent");
  await chooseIn(b, "file.recent", "recent");
  await (await byText(b, '[role="dialog"] button', "New Window")).click();
  await until(b, async () => (await windowsOf(b, "main")).length === 2, "a second project window", 20_000);
  await b.switchToWindow((await windowsOf(b, "main")).find((window) => window !== first)!);
  await b.$(`${TREE} [role="treeitem"]`).waitForDisplayed({ timeout: 20_000, timeoutMsg: "no files in the second project window" });
}

test("closing_the_project_from_the_switcher_leaves_a_usable_welcome_window", { timeout: LIMIT + 60_000 }, async () => {
  await withApp({ project: "acme-mfg" }, async (app) => {
    const b = app.browser;
    await switchTo(b, "main");
    expect(appProcesses(app), "the process of the app").toHaveLength(1);
    await step("Close Project", 15_000, () => closeFromSwitcher(b));
    await welcomeWith(b, 0);
    await openFromWelcome(b, "project");
    await closeLast(app);
  });
});

const QUESTION = '[role="dialog"][aria-label$="Has Unsaved Changes"]';

/** Answers the question about unsaved changes. */
async function answer(b: WebdriverIO.Browser, label: string) {
  await step(`the question about unsaved changes: ${label}`, 30_000, async () => {
    await (await byText(b, `${QUESTION} button`, label, 20_000)).click();
  });
}

/** Types `text` at the end of the source of mfg-de.ttl; `showing` if its tab came back with the source. */
async function editSource(b: WebdriverIO.Browser, text: string, showing = false) {
  await step("typing into the source", 40_000, async () => {
    if (!showing) {
      await openFromProject(b, "mfg-de.ttl");
      await shortcut(b, [Key.Ctrl, Key.Alt, "e"]);
    }
    const source = b.$(".cm-content");
    await source.waitForDisplayed({ timeout: 10_000 });
    await source.click();
    await shortcut(b, [Key.Ctrl, Key.End]);
    await shortcut(b, [Key.Enter]);
    await type(b, text);
  });
}

test("the_file_menu_closes_a_changed_project_once_the_question_is_answered", { timeout: 2 * LIMIT }, async () => {
  await withApp({ project: "acme-mfg", settings: "[save]\non_focus_loss = false\nafter_idle = false\n" }, async (app) => {
    const b = app.browser;
    const file = join(app.project ?? "", "ontologies", "mfg-de.ttl");
    const before = readFileSync(file, "utf8");
    await switchTo(b, "main");
    await editSource(b, "# dropped");
    await mainMenu(b, "File", "file.closeProject");
    await answer(b, "Cancel");
    await dialogClosed(b);
    expect(await windowsOf(b, "welcome")).toHaveLength(0);
    expect(await b.execute(() => document.body.hasAttribute("inert")), "the page takes input again").toBe(false);
    await mainMenu(b, "File", "file.closeProject");
    await answer(b, "Don't Save");
    await welcomeWith(b, 0);
    expect(readFileSync(file, "utf8")).toBe(before);

    // Nothing of the project before is left: no step to undo, no unsaved text.
    await openFromWelcome(b, "project");
    await (await byLabel(b, "Main Menu")).click();
    await (await menuItem(b, "Edit")).click();
    expect(await (await actionItem(b, "edit.undo")).getAttribute("aria-disabled")).toBe("true");
    await dismiss(b);
    await editSource(b, "# kept", true);
    await mainMenu(b, "File", "file.closeProject");
    await answer(b, "Save All");
    await welcomeWith(b, 0);
    await fileHolds(b, file, (text) => text.includes("# kept") && !text.includes("# dropped"), "the saved text");
    await closeLast(app);
  });
});

test("windows_of_a_closed_project_go_with_it_and_another_project_stays", { timeout: 2 * LIMIT }, async () => {
  await withApp({ project: "acme-mfg", recent: "acme-mfg" }, async (app) => {
    const b = app.browser;
    const first = await switchTo(b, "main");
    await openFromProject(b, "glossary.md");
    await leaveFocusMode(b);
    await (await byLabel(b, "Tab Actions")).click();
    await choose(b, "tab.moveToNewWindow");
    await until(b, async () => (await windowsOf(b, "editor")).length === 1, "an editor window", 15_000);
    await switchTo(b, "main");
    await (await toolButton(b, "Classes", "Classes Options")).click();
    await chooseBelow(b, "tool.viewMode", "Window");
    await until(b, async () => (await windowsOf(b, "tool")).length === 1, "a tool window", 15_000);
    await openRecentBeside(b, first);

    await b.switchToWindow(first);
    // The second click comes while the project closes.
    const button = b.$('button[title="Switch Project"], button[data-tip="Switch Project"]');
    await button.click();
    await step("two clicks on Close Project", 15_000, async () => (await actionItem(b, "file.closeProject")).doubleClick());
    await welcomeWith(b, 1);
    await until(b, async () => (await windowsOf(b, "editor")).length + (await windowsOf(b, "tool")).length === 0, "its windows go", 10_000);

    // × hides the welcome window; the other project goes on, and closing it brings the same window again.
    await closeWindow(b);
    await b.pause(1_000);
    expect(appProcesses(app)).toHaveLength(1);
    await switchTo(b, "main");
    await b.$(TREE).waitForDisplayed({ timeout: 15_000 });
    await step("Close Project", 15_000, () => closeFromSwitcher(b));
    await welcomeWith(b, 0);
    // Closed projects do not open again at the next start.
    const user = JSON.parse(readFileSync(join(app.dir, "profile", "data", "user.json"), "utf8")) as { open_at_exit: string[] };
    expect(user.open_at_exit).toEqual([]);
    await closeLast(app);
  });
});

test("exit_ends_the_app_beside_the_welcome_window", { timeout: LIMIT + 60_000 }, async () => {
  await withApp({ project: "acme-mfg", recent: "acme-mfg" }, async (app) => {
    const b = app.browser;
    const first = await switchTo(b, "main");
    await openRecentBeside(b, first);
    await b.switchToWindow(first);
    await step("Close Project", 15_000, () => closeFromSwitcher(b));
    await welcomeWith(b, 1);
    await switchTo(b, "main");
    await step("Exit", 15_000, async () => {
      await mainMenu(b, "File");
      await clickLast(b, await (await actionItem(b, "file.exit")).getElement());
    });
    await ended(app);
  });
});

test("a_tool_window_in_its_own_window_leaves_the_welcome_window", { timeout: LIMIT + 60_000 }, async () => {
  await withApp({ project: "acme-mfg", recent: "acme-mfg" }, async (app) => {
    const b = app.browser;
    const first = await switchTo(b, "main");
    await openRecentBeside(b, first);
    await b.switchToWindow(first);
    await step("Close Project", 15_000, () => closeFromSwitcher(b));
    await welcomeWith(b, 1);

    await switchTo(b, "main");
    await (await toolButton(b, "Classes", "Classes Options")).click();
    await chooseBelow(b, "tool.viewMode", "Window");
    await until(b, async () => (await windowsOf(b, "tool")).length === 1, "a tool window", 15_000);
    await switchTo(b, "tool");
    await b.$('section[aria-label="Classes"]').waitForDisplayed({ timeout: 15_000 });
    await b.pause(1_000);
    // The app goes on for the welcome window after the last project window: it was not hidden.
    await switchTo(b, "main");
    await closeWindow(b);
    await welcomeWith(b, 0);
    expect(appProcesses(app)).toHaveLength(1);
    await closeLast(app);
  });
});

test("a_project_that_cannot_open_leaves_a_welcome_window_that_says_why", { timeout: LIMIT + 60_000 }, async () => {
  await withApp({ project: null, missing: "gone", recent: "acme-mfg" }, async (app) => {
    const b = app.browser;
    await welcomeWith(b, 0);
    await b.$('[role="alert"]').waitForDisplayed({ timeout: 10_000, timeoutMsg: "no reason in the welcome window" });
    await openFromWelcome(b, "recent");
    await step("Close Project", 15_000, () => closeFromSwitcher(b));
    await welcomeWith(b, 0);
    expect(await b.$('[role="alert"]').isExisting(), "the reason of before").toBe(false);
    // × of the welcome window ends the app too.
    await closeLast(app);
  });
});
