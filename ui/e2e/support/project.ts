// Steps of the flows that several of them share: trees, views, tabs.

import { say } from "./words";
import { byLabel, byText, dismiss, Key, mainMenu, shortcut, textOf, type, until } from "./ui";

type Browser = WebdriverIO.Browser;

/** Shows the tool window `title` (e.g. `Classes`, in the language of the app) over its stripe button, unless it shows already. */
export async function showTool(browser: Browser, title: string) {
  const pane = browser.$(`section[aria-label="${title}"]`);
  if (await pane.isDisplayed().catch(() => false)) return;
  // The stripe button, labelled with the shortcut where there is one („Project (Alt+2)“).
  const button = browser.$(`nav[data-stripe] button[aria-label^="${title}"]`);
  await button.waitForDisplayed({ timeout: 10_000, timeoutMsg: `no stripe button for ${title}` });
  await button.click();
  await pane.waitForDisplayed({ timeout: 10_000, timeoutMsg: `the tool window ${title} does not show` });
}

/** Filters the tree of the tool window `title` with `text` (Ctrl+F) and returns the first row that shows `label`. */
export async function treeRow(browser: Browser, title: string, text: string, label = text) {
  await showTool(browser, title);
  // The pane takes the keyboard by a click on its title (the tree may be empty after a filter); Ctrl+F opens or
  // focuses its filter.
  await browser.$(`section[aria-label="${title}"] .pane-h .t`).click();
  await shortcut(browser, [Key.Ctrl, "f"]);
  const filter = await byLabel(browser, say("tool-filter", { name: title }));
  await filter.click();
  await shortcut(browser, [Key.Ctrl, "a"]);
  await type(browser, text);
  return byText(browser, `[role="tree"][aria-label="${title}"] [role="treeitem"]`, label);
}

/** Opens the entity `label` (found with the filter `text`) from the tool window `title` in a tab, and waits until its
 *  view shows: another one that was open before does not count. */
export async function openEntity(browser: Browser, title: string, text: string, label = text) {
  const row = await treeRow(browser, title, text, label);
  await row.doubleClick();
  const view = `.editor [role="tree"][aria-label=${JSON.stringify(label)}]`;
  const shows = async () => {
    for (const element of await browser.$$(view).getElements()) {
      if (await element.isDisplayed().catch(() => false)) return true;
    }
    return false;
  };
  await until(browser, shows, `the view of ${label} shows`, 10_000);
}

/** A button in the head of the tool window `title` (they show when the pointer is over the window), e.g. „New…“. */
export async function toolButton(browser: Browser, title: string, label: string) {
  await showTool(browser, title);
  const section = browser.$(`section[aria-label="${title}"]`);
  await section.moveTo();
  const button = section.$(`button[aria-label="${label}"]`);
  await button.waitForDisplayed({ timeout: 10_000, timeoutMsg: `no button "${label}" in ${title}` });
  return button;
}

/** Opens the file `name` from the Project tool window (filter, then double click), e.g. `mfg-de.ttl`. */
export async function openFromProject(browser: Browser, name: string) {
  const row = await treeRow(browser, say("tool-project"), name);
  await row.doubleClick();
}

/** The row `label` of the open view (a group named after its text). */
export async function viewRow(browser: Browser, label: string) {
  return byLabel(browser, label, "group");
}

/** Leaves the focus mode of a single tab, so that the tab bar with its ⋮ menu shows. */
export async function leaveFocusMode(browser: Browser) {
  if (await browser.$(`[aria-label="${say("focus-actions")}"]`).isExisting()) {
    await mainMenu(browser, say("menu-view"), "view.focusMode");
    await until(browser, () => browser.$(`[aria-label="${say("tabs-actions")}"]`).isExisting(), "tab bar shows");
  } else {
    await dismiss(browser);
  }
}

/** The tabs of all groups, by title. */
export async function tabTitles(browser: Browser): Promise<string[]> {
  return browser.$$('[role="tab"]').map((tab) => textOf(tab).then((t) => t.replace(/\s+/g, " ").trim()));
}
