// Helpers of the flows: windows by page, elements by role and accessible name, menus,
// shortcuts and drags over the WebDriver actions, files on disk.

import { existsSync, readFileSync } from "node:fs";
import { say } from "./words";

type Browser = WebdriverIO.Browser;

/** The pages of the app's windows (`ui/*.html`). */
export type Page = "main" | "welcome" | "splash" | "tool" | "editor";

function pageOf(url: string): Page | null {
  const path = new URL(url).pathname.replace(/^\//, "");
  if (path === "" || path === "index.html") return "main";
  const name = path.replace(/\.html$/, "");
  return ["welcome", "splash", "tool", "editor"].includes(name) ? (name as Page) : null;
}

/** The handles of the windows that show `page`, in the driver's order (not the order they opened in). Leaves the current window as it was. */
export async function windowsOf(browser: Browser, page: Page): Promise<string[]> {
  const current = await browser.getWindowHandle().catch(() => null);
  const found: string[] = [];
  for (const handle of await browser.getWindowHandles()) {
    try {
      await browser.switchToWindow(handle);
      if (pageOf(await browser.getUrl()) === page) found.push(handle);
    } catch {
      // Closed meanwhile.
    }
  }
  if (current) await browser.switchToWindow(current).catch(() => undefined);
  return found;
}

/** Switches to a window showing `page`, waiting up to `ms` for it to appear. With several such windows, an arbitrary
 * one: the driver lists handles in no defined order; `switchToShowing` picks one by its content. */
export async function switchTo(browser: Browser, page: Page, { ms = 30_000 } = {}): Promise<string> {
  let handle: string | undefined;
  await browser.waitUntil(async () => (handle = (await windowsOf(browser, page))[0]) !== undefined, {
    timeout: ms,
    timeoutMsg: `no window ${page}`,
  });
  await browser.switchToWindow(handle as string);
  return handle as string;
}

/** Switches to the window showing `page` that holds an element matching `selector` (an editor window by its view). */
export async function switchToShowing(browser: Browser, page: Page, selector: string, ms = 30_000): Promise<string> {
  let handle: string | undefined;
  await browser.waitUntil(
    async () => {
      for (const candidate of await windowsOf(browser, page)) {
        await browser.switchToWindow(candidate);
        if (await browser.$(selector).isExisting()) {
          handle = candidate;
          return true;
        }
      }
      return false;
    },
    { timeout: ms, timeoutMsg: `no window ${page} showing "${selector}"` },
  );
  return handle as string;
}

/** Waits until `check` holds in the page (polled), with a message for the failure. */
export async function until(browser: Browser, check: () => boolean | Promise<boolean>, what: string, ms = 30_000) {
  await browser.waitUntil(async () => Boolean(await check()), { timeout: ms, timeoutMsg: `timed out: ${what}`, interval: 100 });
}

/** The element with the accessible label `label` (`aria-label`), optionally with `role`, visible. */
export async function byLabel(browser: Browser, label: string, role?: string, ms = 30_000) {
  const roleSel = role ? `[role="${role}"],${role}` : "*";
  const selector = roleSel
    .split(",")
    .map((r) => `${r}[aria-label=${JSON.stringify(label)}]`)
    .join(",");
  const element = browser.$(selector);
  await element.waitForDisplayed({ timeout: ms, timeoutMsg: `no element labelled "${label}"` });
  return element;
}

/** The visible element matching `selector` whose text is `text`; else the first whose text starts with it (a menu
 *  item with its shortcut), else the first that contains it (a tree row with its path). */
export async function byText(browser: Browser, selector: string, text: string, ms = 30_000) {
  let found: WebdriverIO.Element | undefined;
  // What the last attempt saw, for the failure: the texts, or the error that ended it.
  let seen: string[] = [];
  let failure = "";
  try {
    await browser.waitUntil(
      async () => {
        const shown: [WebdriverIO.Element, string][] = [];
        failure = "";
        for (const element of await browser.$$(selector).getElements()) {
          try {
            if (!(await element.isDisplayed())) continue;
            // `innerText` of the page, not WebDriver's text: WebKitWebDriver leaves out the labels of tree rows and
            // menu items (only the badge „C“ or the shortcut came back). Without the check mark column of menu
            // items (✓, ●).
            const shownText = await textOf(element);
            shown.push([element, shownText.replace(/\s+/g, " ").replace(/^[✓●]\s*/, "").trim()]);
          } catch (err) {
            // Drawn anew meanwhile (a tree that refreshes while checks run): the next attempt finds the new one.
            failure = String(err).split("\n")[0];
          }
        }
        seen = shown.map(([, s]) => s);
        found =
          shown.find(([, s]) => s === text)?.[0] ??
          shown.find(([, s]) => s.startsWith(text))?.[0] ??
          shown.find(([, s]) => s.includes(text))?.[0];
        return found !== undefined;
      },
      { timeout: ms, interval: 150 },
    );
  } catch {
    const shown = seen.length > 0 ? seen.slice(0, 12).map((s) => JSON.stringify(s)).join(", ") : "nothing";
    throw new Error(`no "${selector}" with text "${text}"; shown: ${shown}${failure ? `; last error: ${failure}` : ""}`);
  }
  return found as WebdriverIO.Element;
}

/** The text of `element` as shown (`innerText`), on every system the same: WebKitWebDriver's own text leaves out
 *  labels of tree rows and menu items. */
export async function textOf(element: WebdriverIO.Element): Promise<string> {
  return String(await element.getProperty("innerText"));
}

/** Waits until the app runs no task (the status bar's „Running Tasks“ is gone): checks, the language, loading. A
 *  slow machine (CI) is still checking when the first window shows, and its trees and menus change meanwhile. A task
 *  that still shows after `ms` hangs, or the status bar kept one that ended: that fails, naming the task. */
export async function idle(browser: Browser, ms = 60_000) {
  const start = Date.now();
  // Looked up anew each time: a lookup that failed once (an element drawn anew meanwhile) stays failed.
  const button = () => browser.$(`button[title="${say("status-running")}"]`);
  try {
    await until(browser, async () => !(await button().isExisting()), "no running tasks", ms);
  } catch (cause) {
    // Another failure (the window or its session is gone) says itself what it is.
    if (!String(cause).includes("no running tasks")) throw cause;
    const shown = await button().getProperty("innerText").catch(() => "?");
    const text = String(shown).replace(/\s+/g, " ").trim();
    throw new Error(`a task still shows after ${Math.round(ms / 1000)} s: ${text}`, { cause });
  }
  const waited = Date.now() - start;
  if (waited > 5_000) console.log(`waited ${Math.round(waited / 1000)} s until no task ran`);
}

/** Waits until the counted problems of the open view are complete. The view takes the last results a moment after the
 *  task that found them has ended, so `idle` alone comes too early. */
export async function checked(browser: Browser, ms = 60_000) {
  await until(browser, async () => !(await checking(browser)), "the view is still being checked", ms);
}

/** The marks of a view that is still being checked. */
const CHECKING = () => [say("problems-checking"), say("problems-still-checking")].map((name) => `[aria-label="${name}"]`).join(", ");

function checking(browser: Browser): Promise<boolean> {
  return browser.$(CHECKING()).isExisting();
}

/** What the page keeps while it is watched. */
type Watched = Window & { watchedMarks?: { seen: Set<string>; stop: () => void } };

/** What `whileChecked` calls a view that is checked. */
const A_CHECK = "a check";

/** How often `whileChecked` takes again after a task. */
const AGAIN = 2;

/** What `take` gives of a view that is checked and while no task runs, also none that began and ended: its mark may be in
 *  what was taken. A check fails at once, as nothing may start one here; a task comes by itself (a file to look at, an
 *  answer of the web), so after one alone it takes again, says so, and fails if tasks keep coming. */
export async function whileChecked<T>(browser: Browser, take: () => Promise<T>): Promise<T> {
  for (let again = 0; ; again++) {
    const { taken, seen } = await watched(browser, take);
    if (seen.length === 0) return taken;
    if (seen.includes(A_CHECK) || again === AGAIN) throw new Error(`${seen.includes(A_CHECK) ? A_CHECK : seen[0]} ran while the picture was taken`);
    console.warn(`a task ran while the picture was taken; it is taken again (${again + 1} of ${AGAIN})`);
    await idle(browser);
    await checked(browser);
  }
}

/** What `take` gives, and whether a check, a task or both showed meanwhile. */
async function watched<T>(browser: Browser, take: () => Promise<T>): Promise<{ taken: T; seen: string[] }> {
  const running = say("status-running");
  await browser.execute(
    (marks: { selector: string; what: string }[]) => {
      const page = window as Watched;
      page.watchedMarks?.stop();
      const watched = { seen: new Set<string>(), stop: () => observer.disconnect() };
      const look = () => {
        for (const { selector, what } of marks) if (document.querySelector(selector) !== null) watched.seen.add(what);
      };
      const observer = new MutationObserver(look);
      observer.observe(document, { subtree: true, childList: true, attributes: true, attributeFilter: ["aria-label", "title", "data-tip"] });
      look();
      page.watchedMarks = watched;
    },
    [
      { selector: CHECKING(), what: A_CHECK },
      { selector: `button[title="${running}"], button[data-tip="${running}"]`, what: "a task" },
    ],
  );
  /** Ends the watch and says what showed; `undefined` if the page that was watched is gone. */
  const ended = () =>
    browser.execute(() => {
      const page = window as Watched;
      const watched = page.watchedMarks;
      watched?.stop();
      delete page.watchedMarks;
      return watched && { seen: [...watched.seen] };
    });
  const taken = await take().catch(async (error: unknown) => {
    await ended().catch(() => undefined);
    throw error;
  });
  const watch = await ended();
  if (!watch) throw new Error("the page changed while the picture was taken");
  return { taken, seen: watch.seen };
}

/** A menu item (also a submenu or a radio item) of an open menu, by its label. */
export async function menuItem(browser: Browser, label: string) {
  return byText(browser, '[role="menu"] [role="menuitem"], [role="menu"] [role="menuitemradio"], [role="menu"] [role="menuitemcheckbox"]', label);
}

/** The entry of the action `id` in an open menu; for an entry of a list (a quick fix, a tool window, a choice) the one
 *  with the text `label`. */
export async function actionItem(browser: Browser, id: string, label?: string) {
  const selector = `[role="menu"] [data-action=${JSON.stringify(id)}]`;
  if (label !== undefined) return byText(browser, selector, label);
  const element = browser.$(selector);
  await element.waitForDisplayed({ timeout: 30_000, timeoutMsg: `no menu entry of the action ${id}` });
  return element;
}

/** Clicks the entries of the actions `ids` through open menus, e.g. `["file.new", "file.newOntology"]`. */
export async function choose(browser: Browser, ...ids: string[]) {
  for (const id of ids) {
    await (await actionItem(browser, id)).click();
  }
}

/** Clicks the entry `label` of the list the action `id` shows in an open menu. */
export async function chooseIn(browser: Browser, id: string, label: string) {
  await (await actionItem(browser, id, label)).click();
}

/** Opens the submenu of the action `id` in an open menu and clicks its entry `label`. */
export async function chooseBelow(browser: Browser, id: string, label: string) {
  await choose(browser, id);
  await chooseIn(browser, id, label);
}

/** Opens the menu `menu` of the main menu and follows the actions `ids`, e.g. `("File", "file.saveAll")`. The menus of
 *  the main menu are no actions: they go by their name in the language of the app. */
export async function mainMenu(browser: Browser, menu: string, ...ids: string[]) {
  await (await byLabel(browser, say("menu-main"))).click();
  await (await menuItem(browser, menu)).click();
  await choose(browser, ...ids);
}

/** Opens the context menu of `element` with a right click. */
export async function contextMenu(browser: Browser, element: WebdriverIO.Element) {
  await element.click({ button: "right" });
  await browser.$('[role="menu"]').waitForDisplayed({ timeout: 10_000, timeoutMsg: "no context menu" });
}

/** WebDriver key values of the modifiers and special keys. */
export const Key = {
  Ctrl: "",
  Shift: "",
  Alt: "",
  Enter: "",
  Escape: "",
  Delete: "",
  Tab: "",
  Backspace: "",
  F2: "",
  F4: "",
  Up: "",
  Down: "",
  Left: "",
  Right: "",
  Home: "",
  End: "",
} as const;

/** Presses a shortcut such as `[Key.Ctrl, "s"]`: modifiers down, last key, all up. */
export async function shortcut(browser: Browser, keys: string[]) {
  const action = browser.action("key");
  for (const key of keys) action.down(key);
  for (const key of [...keys].reverse()) action.up(key);
  await action.perform();
}

/** Types `text` into the focused element. */
export async function type(browser: Browser, text: string) {
  // One key action per character: in one action for the whole text WebKitWebDriver drops the second of two equal keys.
  // It also drops the Shift of capitals and of the shifted symbols of a US keyboard, so those go as Shift and the
  // unshifted key (the symbols on Linux only, where that driver runs). „Element Send Keys“ is no way out: it hangs in
  // the field of the New Entity dialog under WebView2.
  const shifted: Record<string, string> = process.platform === "linux" ? SHIFTED : {};
  for (const ch of text) {
    const capital = ch !== ch.toLowerCase() && ch.toLowerCase().toUpperCase() === ch;
    const base = shifted[ch];
    await browser.keys(capital ? [Key.Shift, ch.toLowerCase()] : base ? [Key.Shift, base] : [ch]);
  }
}

/** The shifted symbols of a US keyboard and the key each is on. */
const SHIFTED: Record<string, string> = {
  ":": ";",
  _: "-",
  "?": "/",
  '"': "'",
  "<": ",",
  ">": ".",
  "{": "[",
  "}": "]",
  "|": "\\",
  "+": "=",
  "!": "1",
  "@": "2",
  "#": "3",
  $: "4",
  "%": "5",
  "^": "6",
  "&": "7",
  "*": "8",
  "(": "9",
  ")": "0",
  "~": "`",
};

/** The button `text` of the open dialog, once it may be pressed: a dialog keeps its action back until the core checked
 *  the input, and a click before that does nothing. */
export async function dialogButton(browser: Browser, text: string, ms = 30_000) {
  const button = await byText(browser, '[role="dialog"] button', text, ms);
  await button.waitForEnabled({ timeout: ms, timeoutMsg: `the button "${text}" of the dialog stays disabled` });
  return button;
}

/** Waits until no dialog shows; a click while one is still closing would land on it. */
export async function dialogClosed(browser: Browser, ms = 5_000) {
  const dialog = browser.$('[role="dialog"]');
  try {
    await until(browser, async () => !(await dialog.isExisting()), "dialog closed", ms);
  } catch (cause) {
    if (!String(cause).includes("dialog closed")) throw cause;
    // Why it stays: its message, or its buttons while it waits for an answer.
    const shown = await browser.execute(() => {
      const box = document.querySelector<HTMLElement>('[role="dialog"]');
      const buttons = [...(box?.querySelectorAll("button") ?? [])].filter((button) => button.disabled).map((button) => button.innerText.trim());
      return `${box?.innerText.replace(/\s+/g, " ").trim()}; disabled: ${buttons.join(", ") || "nothing"}`;
    }).catch(() => "?");
    throw new Error(`a dialog still shows after ${ms / 1000} s: ${shown}`, { cause });
  }
}

/** Clicks `element` as the last thing its window, or the app, does: from the page, a moment after the driver has its
 *  answer. WebKitWebDriver ends its session with the last window, and a click of its own that closes that one fails. */
export async function clickLast(browser: Browser, element: WebdriverIO.Element) {
  await element.waitForClickable({ timeout: 10_000, timeoutMsg: "what ends the window takes no click" });
  await browser.execute((of: HTMLElement) => void setTimeout(() => of.click(), 100), element as unknown as HTMLElement);
}

/** Drags `from` onto `to` with the pointer, in steps (the app's drags start after a few pixels). */
export async function drag(browser: Browser, from: WebdriverIO.Element, to: WebdriverIO.Element) {
  await browser
    .action("pointer")
    .move({ origin: from })
    .down()
    .move({ origin: from, x: 6, y: 6, duration: 50 })
    .move({ origin: to, duration: 200 })
    .move({ origin: to, x: 2, y: 2, duration: 50 })
    .up()
    .perform();
}

/** Waits until the file `path` exists and `check` holds for its text. */
export async function fileHolds(browser: Browser, path: string, check: (text: string) => boolean, what: string) {
  await until(browser, () => existsSync(path) && check(readFileSync(path, "utf8")), `${path}: ${what}`, 15_000);
}

/** Closes an open menu or popup by a click on its backdrop (top left corner, away from the menu). */
export async function dismiss(browser: Browser) {
  const back = browser.$(".back");
  if (!(await back.isExisting())) return;
  const size = await back.getSize();
  await back.click({ x: Math.round(-size.width / 2 + 4), y: Math.round(-size.height / 2 + 4) });
  await browser.waitUntil(async () => !(await browser.$(".back").isExisting()), { timeout: 5_000, timeoutMsg: "menu still open" });
}
