// Scenes of the project window, one per area of the UI, in both themes: title bar and menu, tool windows, tab bar,
// ontology view, entity view, source text, text tab, popups, context menus, dialogs, Problems, Language; the status bar
// is in every picture. Each theme starts the app anew with acme-mfg and the theme in its profile; the scenes of a theme
// build on each other in their order.

import { afterAll, beforeAll, describe, test } from "vitest";
import { type App, startApp } from "../support/app";
import { leaveFocusMode, openEntity, openFromProject, showTool, treeRow } from "../support/project";
import { sceneStart, shoot, THEMES, themeOf } from "../support/scene";
import { byLabel, byText, choose, contextMenu, dialogClosed, dismiss, Key, mainMenu, shortcut, switchTo, until } from "../support/ui";

type Browser = WebdriverIO.Browser;

/** Expands the row `text` of the tree `tree` unless it is open. */
async function expand(b: Browser, tree: string, text: string) {
  const row = await byText(b, `[role="tree"][aria-label="${tree}"] [role="treeitem"]`, text);
  if ((await row.getAttribute("aria-expanded")) === "false") await row.$(".tchev").click();
  await until(b, async () => (await row.getAttribute("aria-expanded")) === "true", `${text} expanded`);
}

/** Closes an open dialog over its × and an open menu or popup over its backdrop. */
async function closeAll(b: Browser) {
  const dialog = b.$('[role="dialog"]');
  if (await dialog.isExisting()) {
    await dialog.$('button[aria-label="Close"]').click();
    await dialogClosed(b);
  }
  await dismiss(b);
}

const MACHINE = { text: "Machine", label: "Maschine", iri: "https://w3id.org/acme/mfg#Machine" };
const VIEW = `[role="tree"][aria-label="${MACHINE.label}"]`;

for (const theme of THEMES) {
  describe(theme, () => {
    let app: App;
    beforeAll(async () => {
      app = await startApp({ project: "acme-mfg", theme: themeOf(theme), ...sceneStart(theme) });
      await switchTo(app.browser, "main");
    });
    afterAll(async () => {
      await app?.close();
    });

    // Title bar, the tool windows Entities (Classes below owl:Thing), Project (its folders) and Problems, the tab of
    // the current ontology with its view, the status bar (the tokens of the theme).
    test(`scene_project_window_${theme}`, async () => {
      const b = app.browser;
      await showTool(b, "Classes");
      await expand(b, "Classes", "owl:Thing");
      await expand(b, "Project", "ontologies");
      // Problems lists a row that is in the picture, so the picture does not catch an empty tree.
      await byText(b, '[role="tree"][aria-label="Problems"] [role="treeitem"]', "The catalog maps");
      await shoot(b, `project-window-${theme}`);
    });

    test(`scene_main_menu_${theme}`, async () => {
      const b = app.browser;
      await (await byLabel(b, "Main Menu")).click();
      await byText(b, '[role="menu"] [role="menuitem"]', "File");
      await shoot(b, `main-menu-${theme}`);
      await closeAll(b);
    });

    test(`scene_context_menu_${theme}`, async () => {
      const b = app.browser;
      await contextMenu(b, await treeRow(b, "Classes", MACHINE.text, MACHINE.label));
      await byText(b, '[role="menu"] [role="menuitem"]', "New Subclass…");
      await shoot(b, `context-menu-${theme}`);
      await closeAll(b);
    });

    test(`scene_new_subclass_dialog_${theme}`, async () => {
      const b = app.browser;
      await contextMenu(b, await treeRow(b, "Classes", MACHINE.text, MACHINE.label));
      await choose(b, "entity.newBelow");
      await b.$('[role="dialog"][aria-label^="New"]').waitForDisplayed({ timeout: 5_000 });
      await shoot(b, `dialog-${theme}`);
      await closeAll(b);
    });

    // The entity view of Machine beside the ontology's tab: two tabs, so the tab bar shows.
    test(`scene_entity_view_${theme}`, async () => {
      const b = app.browser;
      await openEntity(b, "Classes", MACHINE.text, MACHINE.label);
      await leaveFocusMode(b);
      await byText(b, `${VIEW} *`, MACHINE.iri);
      await shoot(b, `entity-view-${theme}`);
    });

    // F2 pins the popup for the first counted problem of the view.
    test(`scene_problem_popup_${theme}`, async () => {
      const b = app.browser;
      await (await byText(b, `${VIEW} *`, MACHINE.iri)).click();
      await shortcut(b, [Key.F2]);
      await byText(b, "button.fix", "Replace with PLC", 5_000);
      await shoot(b, `popup-${theme}`);
      await closeAll(b);
    });

    test(`scene_tab_bar_${theme}`, async () => {
      const b = app.browser;
      // Two more tabs: the other ontology and a class without a label (shown by its name).
      await openFromProject(b, "mfg.ttl");
      await openEntity(b, "Classes", "QualityStandard");
      await until(b, async () => (await b.$$('[role="tab"]').length) >= 4, "four tabs");
      await shoot(b, `tab-bar-${theme}`);
    });

    test(`scene_source_text_${theme}`, async () => {
      const b = app.browser;
      await (await byText(b, '[role="tab"]', "mfg")).click();
      await shortcut(b, [Key.Ctrl, Key.Alt, "e"]);
      await b.$(".cm-content").waitForDisplayed({ timeout: 10_000 });
      await shoot(b, `source-text-${theme}`);
      await shortcut(b, [Key.Ctrl, Key.Alt, "e"]);
      await until(b, async () => !(await b.$(".cm-content").isExisting()), "view again");
    });

    test(`scene_text_tab_${theme}`, async () => {
      const b = app.browser;
      await openFromProject(b, "README.md");
      await b.$(".cm-content").waitForDisplayed({ timeout: 10_000 });
      await shoot(b, `text-tab-${theme}`);
    });

    // The Problems tool window narrowed by its filter (all problems of the project).
    test(`scene_problems_${theme}`, async () => {
      const b = app.browser;
      await treeRow(b, "Problems", "controls", "controls has no inverse");
      await shoot(b, `problems-${theme}`);
    });

    test(`scene_language_${theme}`, async () => {
      const b = app.browser;
      // The window follows the ontology of the foreground tab: mfg, not the text tab.
      await (await byText(b, '[role="tab"]', "mfg")).click();
      await mainMenu(b, "View", "view.tool.language");
      await b.$('section[aria-label="Language"]').waitForDisplayed({ timeout: 10_000 });
      await until(b, async () => (await b.$$('section[aria-label="Language"] .grp').length) > 0, "language groups");
      await shoot(b, `language-${theme}`);
    });
  });
}
