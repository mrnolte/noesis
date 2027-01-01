// Scenes of the project window, one per area of the UI, in both themes and
// languages: title bar and menu, tool windows, tab bar,
// ontology view, entity view, source text, text tab, popups, context menus, dialogs, Problems, Language; the status bar
// is in every picture. Each look starts the app anew with acme-mfg and the look in its profile; the scenes of a look
// build on each other in their order.

import { afterAll, beforeAll, describe, test } from "vitest";
import { type App, startApp } from "../support/app";
import { leaveFocusMode, openEntity, openFromProject, showTool, treeRow } from "../support/project";
import { LOOKS, sceneStart, shoot } from "../support/scene";
import { byLabel, byText, choose, contextMenu, dialogClosed, dismiss, Key, mainMenu, shortcut, switchTo, until } from "../support/ui";
import { say } from "../support/words";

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
    await dialog.$(`button[aria-label="${say("button-close")}"]`).click();
    await dialogClosed(b);
  }
  await dismiss(b);
}

const MACHINE = { text: "Machine", iri: "https://w3id.org/acme/mfg#Machine" };
/** The names of the entities by the language of the look: the picture shows the labels in that language. */
const NAMES = {
  en: { machine: "machine", controls: "controls", plc: "programmable logic controller" },
  de: { machine: "Maschine", controls: "steuert", plc: "speicherprogrammierbare Steuerung" },
};
/** The names of the tool windows. */
const classes = () => say("kind-plural-title", { kind: "Class" });
const project = () => say("tool-project");
const problems = () => say("menu-problems");

for (const look of LOOKS) {
  describe(look.name, () => {
    const names = NAMES[look.language];
    const VIEW = `[role="tree"][aria-label="${names.machine}"]`;
    let app: App;
    beforeAll(async () => {
      app = await startApp({ project: "acme-mfg", ...sceneStart(look) });
      await switchTo(app.browser, "main");
    });
    afterAll(async () => {
      await app?.close();
    });

    // Title bar, the tool windows Entities (Classes below owl:Thing), Project (its folders) and Problems, the tab of
    // the current ontology with its view, the status bar (the tokens of the theme).
    test(`scene_project_window_${look.name}`, async () => {
      const b = app.browser;
      await showTool(b, classes());
      await expand(b, classes(), "owl:Thing");
      await expand(b, project(), "ontologies");
      // Problems lists a row that is in the picture, so the picture does not catch an empty tree.
      await byText(b, `[role="tree"][aria-label="${problems()}"] [role="treeitem"]`, "acme-qa-1.4.0.owl");
      await shoot(b, `project-window-${look.name}`);
    });

    test(`scene_main_menu_${look.name}`, async () => {
      const b = app.browser;
      await (await byLabel(b, say("menu-main"))).click();
      await byText(b, '[role="menu"] [role="menuitem"]', say("menu-file"));
      await shoot(b, `main-menu-${look.name}`);
      await closeAll(b);
    });

    test(`scene_context_menu_${look.name}`, async () => {
      const b = app.browser;
      await contextMenu(b, await treeRow(b, classes(), MACHINE.text, names.machine));
      await byText(b, '[role="menu"] [role="menuitem"]', say("kind-new-below-asking", { kind: "Class" }));
      await shoot(b, `context-menu-${look.name}`);
      await closeAll(b);
    });

    test(`scene_new_subclass_dialog_${look.name}`, async () => {
      const b = app.browser;
      await contextMenu(b, await treeRow(b, classes(), MACHINE.text, names.machine));
      await choose(b, "entity.newBelow");
      await b.$(`[role="dialog"][aria-label^="${say("kind-new-below", { kind: "Class" })}"]`).waitForDisplayed({ timeout: 5_000 });
      await shoot(b, `dialog-${look.name}`);
      await closeAll(b);
    });

    // The page with options of both layers.
    test(`scene_settings_${look.name}`, async () => {
      const b = app.browser;
      await shortcut(b, [Key.Ctrl, Key.Alt, "s"]);
      await b.$('[role="dialog"] [data-page="formatting"]').waitForDisplayed({ timeout: 10_000 });
      await b.$('[role="dialog"] [data-page="formatting"]').click();
      await b.$('[role="dialog"] [data-key="write.read_back"]').waitForDisplayed({ timeout: 5_000 });
      await shoot(b, `settings-${look.name}`);
      await closeAll(b);
    });

    // The rules of the diagnostics, and the files and language targets of the project.
    for (const [page, key] of [
      ["inspections", "diagnostics.rules"],
      ["project", "language.target"],
    ]) {
      test(`scene_settings_${page}_${look.name}`, async () => {
        const b = app.browser;
        await shortcut(b, [Key.Ctrl, Key.Alt, "s"]);
        await b.$(`[role="dialog"] [data-page="${page}"]`).waitForDisplayed({ timeout: 10_000 });
        await b.$(`[role="dialog"] [data-page="${page}"]`).click();
        await b.$(`[role="dialog"] [data-key="${key}"]`).waitForDisplayed({ timeout: 5_000 });
        await shoot(b, `settings-${page}-${look.name}`);
        await closeAll(b);
      });
    }

    // The entity view of Machine beside the ontology's tab: two tabs, so the tab bar shows.
    test(`scene_entity_view_${look.name}`, async () => {
      const b = app.browser;
      await openEntity(b, classes(), MACHINE.text, names.machine);
      await leaveFocusMode(b);
      await byText(b, `${VIEW} *`, MACHINE.iri);
      await shoot(b, `entity-view-${look.name}`);
    });

    // F2 pins the popup for the first counted problem of the view.
    test(`scene_problem_popup_${look.name}`, async () => {
      const b = app.browser;
      await (await byText(b, `${VIEW} *`, MACHINE.iri)).click();
      await shortcut(b, [Key.F2]);
      await byText(b, "button.fix", say("fix-replace-with", { entity: names.plc }), 5_000);
      await shoot(b, `popup-${look.name}`);
      await closeAll(b);
    });

    test(`scene_tab_bar_${look.name}`, async () => {
      const b = app.browser;
      // Two more tabs: the other ontology and a class without a label (shown by its name).
      await openFromProject(b, "mfg.ttl");
      await openEntity(b, classes(), "QualityStandard");
      await until(b, async () => (await b.$$('[role="tab"]').length) >= 4, "four tabs");
      await shoot(b, `tab-bar-${look.name}`);
    });

    test(`scene_source_text_${look.name}`, async () => {
      const b = app.browser;
      await (await byText(b, '[role="tab"]', "mfg")).click();
      await shortcut(b, [Key.Ctrl, Key.Alt, "e"]);
      await b.$(".cm-content").waitForDisplayed({ timeout: 10_000 });
      await shoot(b, `source-text-${look.name}`);
      await shortcut(b, [Key.Ctrl, Key.Alt, "e"]);
      await until(b, async () => !(await b.$(".cm-content").isExisting()), "view again");
    });

    test(`scene_text_tab_${look.name}`, async () => {
      const b = app.browser;
      await openFromProject(b, "README.md");
      await b.$(".cm-content").waitForDisplayed({ timeout: 10_000 });
      await shoot(b, `text-tab-${look.name}`);
    });

    // The Problems tool window narrowed by its filter (all problems of the project).
    test(`scene_problems_${look.name}`, async () => {
      const b = app.browser;
      await treeRow(b, problems(), "controls", names.controls);
      await shoot(b, `problems-${look.name}`);
    });

    test(`scene_language_${look.name}`, async () => {
      const b = app.browser;
      // The window follows the ontology of the foreground tab: mfg, not the text tab.
      await (await byText(b, '[role="tab"]', "mfg")).click();
      await mainMenu(b, say("menu-view"), "view.tool.language");
      await b.$(`section[aria-label="${say("language-window")}"]`).waitForDisplayed({ timeout: 10_000 });
      await until(b, async () => (await b.$$(`section[aria-label="${say("language-window")}"] .grp`).length) > 0, "language groups");
      await shoot(b, `language-${look.name}`);
    });
  });
}
