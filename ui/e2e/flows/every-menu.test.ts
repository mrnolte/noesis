// Every menu of the table of actions and places opened once, with its submenus: each entry has a name and is an action of
// that table, and every action of it showed in some menu.

import { readFileSync } from "node:fs";
import { join } from "node:path";
import { afterAll, beforeAll, expect, test } from "vitest";
import { type App, startApp } from "../support/app";
import { annotation, leaveFocusMode, openEntity, openFromProject, showTool, treeRow } from "../support/project";
import { byText, checked, choose, contextMenu, dismiss, idle, Key, mainMenu, shortcut, switchTo, until } from "../support/ui";

type Browser = WebdriverIO.Browser;

let app: App;
beforeAll(async () => {
  // Rows move only in the order of the document: no other order has the entries for it.
  app = await startApp({ project: "acme-mfg", settings: '[editor]\nrow_order = "document"\n' });
});
afterAll(async () => {
  await app?.close();
});

/** The ids of the actions, from the table. */
const ACTIONS = [...readFileSync(join(import.meta.dirname, "../../src/lib/actions/places.md"), "utf8").matchAll(/^\| .*? \| `([\w.]+)` \|/gm)].map((match) => match[1]);

/** The places of the table, each a menu. */
const PLACES = new Set(
  [...readFileSync(join(import.meta.dirname, "../../src/lib/actions/places.md"), "utf8").matchAll(/^\| .*? \| `[\w.]+` \| .*? \| (.*?) \| [^|]* \|$/gm)].flatMap((match) =>
    match[1].split(", ").map((place) => place.replace(" (mouse only)", "")),
  ),
);
/** The place that is no menu: its actions are buttons in the text. */
const NO_MENU = "Source Not Taken";

/** The actions that show in no menu here, each with its reason; those of developers show in some builds only. */
const NOT_SHOWN: Record<string, string> = {
  "draft.applyAgain": "buttons in the text, not a menu",
  "draft.copy": "buttons in the text, not a menu",
  "draft.discard": "buttons in the text, not a menu",
};

interface Entry {
  name: string;
  action: string | null;
  submenu: boolean;
}

/** The entries of the menu level `level` (0: the menu itself). */
const entriesAt = (b: Browser, level: number): Promise<Entry[]> =>
  b.execute((at: number) => {
    const menu = document.querySelectorAll(".menu-pop")[at];
    return [...(menu?.querySelectorAll<HTMLElement>("button.mi") ?? [])].map((entry) => ({
      name: (entry.querySelector(".t")?.textContent ?? entry.textContent ?? "").trim(),
      action: entry.dataset.action ?? null,
      submenu: entry.getAttribute("aria-haspopup") === "menu" && entry.getAttribute("aria-disabled") !== "true",
    }));
  }, level);

const seen = new Set<string>();
/** The menus that opened: by the names of their places, else as the test calls them. */
const opened = new Set<string>();

/** Looks at the open menu `name` (its place in the table, where it has one) with all its submenus, then closes it. `actions`:
 *  whether its entries are actions. */
async function look(b: Browser, name: string, { actions = true } = {}) {
  await b.$(".menu-pop").waitForDisplayed({ timeout: 10_000, timeoutMsg: `${name}: no menu` });
  const visit = async (level: number, path: string) => {
    const entries = await entriesAt(b, level);
    opened.add(path);
    expect(entries.length, `${path}: entries`).toBeGreaterThan(0);
    expect(entries.filter((entry) => entry.name === ""), `${path}: entries without a name`).toEqual([]);
    for (const [at, entry] of entries.entries()) {
      if (entry.action !== null) seen.add(entry.action);
      // The menus of the main menu are no actions.
      else if (actions && !entry.submenu) throw new Error(`${path} › ${entry.name}: no action`);
      if (!entry.submenu) continue;
      await b.$$(".menu-pop")[level].$$("button.mi")[at].click();
      await until(b, async () => (await entriesAt(b, level + 1)).length > 0, `${path} › ${entry.name} opens`, 10_000);
      await visit(level + 1, `${path} › ${entry.name}`);
    }
  };
  await visit(0, name);
  await dismiss(b);
  await until(b, async () => !(await b.$(".menu-pop").isExisting()), `${name} closed`, 5_000);
}

/** Selects the row with the part `selector` of the open view and the one below it, and looks at their menu. */
async function onSelected(b: Browser, name: string, selector: string) {
  await inView(b, selector);
  await b.execute(() => document.querySelector("[data-probe]")!.closest<HTMLElement>(".cell")!.focus());
  await shortcut(b, [Key.Shift, Key.Down]);
  // In this view: those behind it keep their own.
  await until(b, () => b.execute(() => document.querySelector("[data-probe]")!.closest(".viewport")!.querySelectorAll(".cell.selected").length === 2), `${name}: two are selected`, 5_000);
  await onPart(b, name, selector);
}

/** Opens the menu of the button `selector` with Enter and looks at it. */
async function byKey(b: Browser, name: string, selector: string, options?: { actions?: boolean }) {
  await b.$(selector).waitForExist({ timeout: 10_000, timeoutMsg: `${name}: no button` });
  await b.execute((of: string) => document.querySelector<HTMLElement>(of)!.focus(), selector);
  await shortcut(b, [Key.Enter]);
  await look(b, name, options);
}

/** Scrolls the open view until an element `selector` shows in it with nothing over it, and gives it. */
async function inView(b: Browser, selector: string): Promise<WebdriverIO.Element> {
  const step = (first: boolean) =>
    b.execute(
      (of: string, start: boolean) => {
        const view = [...document.querySelectorAll<HTMLElement>(".editor .viewport")].find((e) => e.offsetParent !== null)!;
        if (start) view.scrollTop = 0;
        document.querySelectorAll("[data-probe]").forEach((e) => e.removeAttribute("data-probe"));
        const free = [...view.closest(".editor")!.querySelectorAll<HTMLElement>(of)].find((e) => {
          const box = e.getBoundingClientRect();
          return box.width > 0 && e.contains(document.elementFromPoint(box.left + box.width / 2, box.top + box.height / 2));
        });
        free?.setAttribute("data-probe", "");
        if (free) return "found";
        const before = view.scrollTop;
        view.scrollTop += 150;
        return view.scrollTop === before ? "end" : "on";
      },
      selector,
      first,
    );
  for (let at = 0; at < 400; at++) {
    const now = await step(at === 0);
    if (now === "found") return b.$("[data-probe]").getElement();
    if (now === "end") break;
    await b.pause(50);
  }
  throw new Error(`the view shows no ${selector}`);
}

async function onPart(b: Browser, name: string, selector: string) {
  // The view draws its rows anew when a task or a check of it ends.
  await idle(b);
  await checked(b);
  await contextMenu(b, await inView(b, selector));
  await look(b, name);
}

test("every_menu_opens_and_names_its_entries", async () => {
  const b = app.browser;
  await switchTo(b, "main");
  await openFromProject(b, "mfg.ttl");
  await leaveFocusMode(b);
  await idle(b);
  await checked(b);

  await byKey(b, "Main Menu", '[data-menu-button="main"]');
  await byKey(b, "Project Switcher", ".wid");
  await byKey(b, "Tab Actions", '[aria-label="Tab Actions"]');
  await contextMenu(b, await byText(b, '[role="tab"]', "mfg"));
  await look(b, "Tab");
  for (const tool of ["Classes", "Project", "Problems", "Language", "Notifications"]) {
    await showTool(b, tool);
    await byKey(b, "Tool Window Options", `[aria-label="${tool} Options"]`, { actions: false });
  }

  // The trees.
  await byKey(b, "New File", 'section[aria-label="Project"] [aria-haspopup="menu"]');
  await contextMenu(b, await treeRow(b, "Project", "mfg.ttl"));
  await look(b, "File");
  await contextMenu(b, await treeRow(b, "Classes", "Machine", "machine"));
  await look(b, "Entity");
  await showTool(b, "Entities");
  await contextMenu(b, await byText(b, '[role="tree"][aria-label="Entities"] [role="treeitem"]', "Object Properties"));
  await look(b, "Kind of Entity");
  await contextMenu(b, await treeRow(b, "Problems", "controls", "controls has no inverse"));
  await look(b, "Problem");

  // The parts of the view of an ontology and of an entity.
  await (await byText(b, '[role="tab"]', "mfg")).click();
  await onPart(b, "Path", '[data-menu="path"]');
  await onPart(b, "Section", ".sec-t");
  await onPart(b, "Group", ".grp-t");
  await onPart(b, "IRI", ".iri .lbl");
  await onPart(b, "Import", '[aria-label^="Import "] .num');
  await onPart(b, "Import of the Web", '[aria-label="Import http://www.w3.org/2006/time"] .num');
  await onPart(b, "Prefix", '[aria-label^="Prefix "] .num');
  await onSelected(b, "Selected Prefixes", '[aria-label^="Prefix bfo"] .num');
  // An ontology of the web is read-only.
  await contextMenu(b, await inView(b, '[aria-label="Import http://www.w3.org/2006/time"] .num'));
  await choose(b, "ontology.open");
  await until(b, () => b.$('.editor [data-href="http://www.w3.org/2006/time#2016"]').isExisting(), "the ontology of time shows", 20_000);
  await onPart(b, "Read-Only Row", '.row[role="group"]');
  // An import says which catalog it came by.
  await openFromProject(b, "bfo-2020.owl");
  await checked(b);
  await onPart(b, "Catalog", '[data-menu="catalog"]');
  await openFromProject(b, "mfg-de.ttl");
  await checked(b);
  await onPart(b, "Indirect Import", '[aria-label^="Indirect Import "] [aria-label="Loaded"]');
  await openEntity(b, "Classes", "Machine", "machine");
  await onPart(b, "Reference", '[role="group"] [data-ref]');
  await onPart(b, "Ontology of a Row", "button.ont");
  await onPart(b, "Row", annotation("label", "Maschine"));

  await onSelected(b, "Selected Rows", annotation("label", "Maschine"));
  await onPart(b, "View", ".editor .ann-head");

  // The tab of an entity, alone, beside another group and as a preview.
  await contextMenu(b, await byText(b, '[role="tab"]', "machine"));
  await choose(b, "tab.splitRight");
  await until(b, async () => (await b.$$('[role="tablist"]').length) > 1, "a second group", 10_000);
  await contextMenu(b, await byText(b, '[role="tab"]', "machine"));
  await look(b, "Tab of an Entity");
  await mainMenu(b, "Window", "tab.openPreview");
  await mainMenu(b, "Window");
  await b.$('[data-action="tab.keepOpen"]').waitForDisplayed({ timeout: 10_000, timeoutMsg: "the menu of the preview tab" });
  seen.add("tab.keepOpen");
  await dismiss(b);

  await mainMenu(b, "View", "view.focusMode");
  await byKey(b, "Focus Mode Actions", '[aria-label="Focus Mode Actions"]');
  await leaveFocusMode(b);

  expect([...PLACES].filter((place) => !opened.has(place)), "menus that did not open").toEqual([NO_MENU]);
  expect([...seen].filter((action) => !ACTIONS.includes(action)), "actions of no table").toEqual([]);
  expect(ACTIONS.filter((action) => !seen.has(action) && !action.startsWith("dev.")).sort(), "actions in no menu").toEqual(Object.keys(NOT_SHOWN).sort());
}, 300_000);
