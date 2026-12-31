// Tabs, tool windows and project windows: for every action on projects, windows, tabs and tool windows at least one
// of its ways — main menu (M), context menu (K), ⋮ menu, shortcut (T), drag (Z).

import { afterAll, beforeAll, expect, test } from "vitest";
import { type App, startApp } from "../support/app";
import { leaveFocusMode, openEntity, openFromProject, tabTitles, toolButton } from "../support/project";
import { byLabel, byText, choose, chooseBelow, contextMenu, drag, Key, mainMenu, shortcut, switchTo, switchToShowing, textOf, type, until, windowsOf } from "../support/ui";

let app: App;
beforeAll(async () => {
  // A window that loses the focus, also to another program, would save the drafts these flows compare.
  app = await startApp({ project: "acme-mfg", settings: "[save]\non_focus_loss = false\n" });
});
afterAll(async () => {
  await app?.close();
});

const TABLIST = '[role="tablist"][aria-label="Tabs"]';

test("flow_tabs", async () => {
  const b = app.browser;
  await switchTo(b, "main");
  await openFromProject(b, "mfg-de.ttl");
  await openEntity(b, "Classes", "Machine", "Maschine");
  await leaveFocusMode(b);
  await until(b, async () => (await tabTitles(b)).length === 2, "two tabs");

  // T: Ctrl+Shift+Tab goes to the tab before, Ctrl+Tab to the next one.
  const active = async () => (await textOf(await b.$('[role="tab"][aria-selected="true"]').getElement())).trim();
  const entity = await active();
  await shortcut(b, [Key.Ctrl, Key.Shift, Key.Tab]);
  await until(b, async () => (await active()) !== entity, "the tab before", 5_000);
  await shortcut(b, [Key.Ctrl, Key.Tab]);
  await until(b, async () => (await active()) === entity, "the next tab", 5_000);

  // ⋮: Split Right makes a second group.
  await (await byLabel(b, "Tab Actions")).click();
  await choose(b, "tab.splitRight");
  await until(b, async () => (await b.$$(TABLIST).length) === 2, "two groups");

  // Z: the tab dragged back onto the first group's tab bar joins it.
  const groups = await b.$$(TABLIST).getElements();
  const moved = await groups[1].$('[role="tab"]');
  await drag(b, moved, groups[0]);
  await until(b, async () => (await b.$$(TABLIST).length) === 1, "one group again");

  // T: Ctrl+F4 closes the active tab; K: the context menu of a tab closes it.
  await shortcut(b, [Key.Ctrl, Key.F4]);
  await until(b, async () => (await tabTitles(b)).length === 1, "one tab after Ctrl+F4");
  await leaveFocusMode(b);
  await contextMenu(b, await b.$('[role="tab"]'));
  await choose(b, "tab.close");
  await until(b, async () => (await tabTitles(b)).length === 0, "no tab after Close");
  // M: the closed tab comes back.
  await mainMenu(b, "Window", "tab.reopenClosed");
  await until(b, async () => (await tabTitles(b)).length === 1, "reopened");
});

test("a_remote_drop_reports_conflicting_text_and_preserves_both_drafts", async () => {
  const b = app.browser;
  const draft = async (marker: string) => {
    const editor = b.$(".cm-content");
    await editor.waitForDisplayed({ timeout: 10_000 });
    await editor.click();
    await shortcut(b, [Key.Ctrl, Key.End]);
    await type(b, marker);
    await until(b, async () => (await textOf(await editor.getElement())).includes(marker), "local draft");
  };

  await switchTo(b, "main");
  await openFromProject(b, "glossary.md");
  await leaveFocusMode(b);
  await (await byLabel(b, "Tab Actions")).click();
  await choose(b, "tab.moveToNewWindow");
  await switchToShowing(b, "editor", ".cm-content");
  await draft(" Destination draft.");
  const destination = await b.execute(() => {
    const native = Reflect.get(window, "__TAURI_INTERNALS__") as { metadata: { currentWindow: { label: string } } };
    return native.metadata.currentWindow.label;
  });

  await switchTo(b, "main");
  await openFromProject(b, "glossary.md");
  const editor = b.$(".cm-content");
  await editor.waitForDisplayed({ timeout: 10_000 });
  const saved = await textOf(await editor.getElement());
  await draft(" Origin draft.");
  const outgoing = await textOf(await editor.getElement());
  // Call the native drop at its IPC boundary so the test is independent of window placement.
  const error = await b.execute(async (label, text, savedText) => {
    const native = Reflect.get(window, "__TAURI_INTERNALS__") as {
      invoke: (name: string, args: object) => Promise<unknown>;
    };
    try {
      await native.invoke("drop_tab", {
        label,
        tab: { target: { type: "File", path: "docs/glossary.md" }, mode: "editor",
          unsaved: { text, saved: savedText, hash: null }, view: null },
        at: { x: 0, y: 0 },
      });
      return null;
    } catch (error) {
      return typeof error === "object" && error !== null && "message" in error ? JSON.stringify(error.message) : String(error);
    }
  }, destination, outgoing, saved);
  expect(error).toContain("app-draft-differs");
  expect(await textOf(await editor.getElement())).toContain(" Origin draft.");
  await switchToShowing(b, "editor", ".cm-content");
  expect(await textOf(await b.$(".cm-content").getElement())).toContain(" Destination draft.");
});

test("flow_tool_windows", async () => {
  const b = app.browser;
  await switchTo(b, "main");
  const project = '[role="tree"][aria-label="Project"]';
  const shown = () => b.$(project).isDisplayed().catch(() => false);

  // T: Alt+2 hides and shows the Project tool window (a click gives the page the keyboard first).
  await b.$(project).click();
  const before = await shown();
  await shortcut(b, [Key.Alt, "2"]);
  await until(b, async () => (await shown()) !== before, "Alt+2 toggles Project");
  await shortcut(b, [Key.Alt, "2"]);
  await until(b, async () => (await shown()) === before, "Alt+2 toggles Project back");
  if (!(await shown())) await (await byLabel(b, "Project (Alt+2)")).click();

  // M: View › Language shows the Language tool window, which is hidden by default; ⋮ › Hide hides it again.
  const language = 'section[aria-label="Language"]';
  expect(await b.$(language).isDisplayed().catch(() => false)).toBe(false);
  await mainMenu(b, "View", "view.tool.language");
  await until(b, () => b.$(language).isDisplayed().catch(() => false), "View › Language shows it");
  await (await toolButton(b, "Language", "Language Options")).click();
  await choose(b, "tool.hide");
  await until(b, async () => !(await b.$(language).isDisplayed().catch(() => false)), "⋮ › Hide hides it");

  // ⋮: View Mode „Window“ opens the tool window in a window of its own.
  await (await toolButton(b, "Project", "Project Options")).click();
  await chooseBelow(b, "tool.viewMode", "Window");
  await switchTo(b, "tool");
  await byText(b, '[role="tree"][aria-label="Project"] [role="treeitem"]', "ontologies");
  await switchTo(b, "main");
  await until(b, async () => (await windowsOf(b, "tool")).length === 1, "a tool window");
});
