// The settings dialog: what it changes counts at once in every window, a change in the project can be undone, and the
// open dialog follows the settings files.

import { existsSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { afterAll, afterEach, beforeAll, expect, test } from "vitest";
import { type App, startApp } from "../support/app";
import { leaveFocusMode, openEntity, openFromProject, tabTitles, treeRow } from "../support/project";
import { byLabel, byText, choose, dialogButton, dialogClosed, fileHolds, Key, mainMenu, shortcut, switchTo, switchToShowing, textOf, type, until } from "../support/ui";
import { say, speaks } from "../support/words";

type Browser = WebdriverIO.Browser;

const MACHINE = '[role="tree"][aria-label="machine"]';

let app: App;
/** The settings file of the project at the start; `null`: there is none. */
let settings: string | null;
beforeAll(async () => {
  app = await startApp({ project: "acme-mfg" });
  settings = textOfFile(projectFile());
});
afterAll(async () => {
  await app?.close();
});
// A dialog one test left open must not block the next, nor the settings of one that failed half way change it.
afterEach(async ({ task }) => {
  const b = app.browser;
  const dialog = b.$('[role="dialog"]');
  if (await dialog.isExisting()) {
    await (await dialogButton(b, say("button-cancel"))).click();
    await dialogClosed(b);
  }
  if (task.result?.state !== "fail" || textOfFile(projectFile()) === settings) return;
  if (settings === null) rmSync(projectFile());
  else writeFileSync(projectFile(), settings);
});

const userFile = () => join(app.dir, "profile", "settings.toml");
const projectFile = () => join(app.project as string, ".noesis", "settings.toml");
const textOfFile = (path: string) => (existsSync(path) ? readFileSync(path, "utf8") : null);
const option = (key: string) => `[role="dialog"] [data-key="${key}"]`;

/** Shows the page `page` of the open dialog. */
async function showPage(b: Browser, page: string) {
  const entry = b.$(`[role="dialog"] [data-page="${page}"]`);
  await entry.waitForDisplayed({ timeout: 10_000 });
  await entry.click();
  await until(b, async () => (await entry.getAttribute("aria-current")) === "page", `the page ${page}`);
}

/** Opens the dialog with its keys, on `page`. */
async function openSettings(b: Browser, page: string) {
  await shortcut(b, [Key.Ctrl, Key.Alt, "s"]);
  await b.$(`[role="dialog"][aria-label="${say("settings-title")}"]`).waitForDisplayed({ timeout: 10_000 });
  await showPage(b, page);
}

async function press(b: Browser, name: string) {
  await (await dialogButton(b, name)).click();
}

/** The theme and the language the current window shows. */
const look = (b: Browser) => b.execute(() => [document.documentElement.dataset.theme, document.documentElement.lang]);

test("flow_settings_apply_in_every_window", async () => {
  const b = app.browser;
  const main = await switchTo(b, "main");
  await openEntity(b, "Classes", "Machine", "machine");
  await leaveFocusMode(b);
  await (await byLabel(b, "Tab Actions")).click();
  await choose(b, "tab.moveToNewWindow");
  const editor = await switchToShowing(b, "editor", MACHINE);

  await b.switchToWindow(main);
  await mainMenu(b, "File", "file.settings");
  await showPage(b, "appearance");
  await (await byText(b, '[role="dialog"] [role="radio"]', "Islands Light")).click();
  await showPage(b, "languages");
  await (await byText(b, `${option("appearance.language")} label`, "Deutsch")).click();
  await press(b, "Apply");
  speaks("de");
  // The open dialog changes its words and has nothing left to save.
  await b.$(`[role="dialog"][aria-label="${say("settings-title")}"]`).waitForDisplayed({ timeout: 10_000 });
  for (const window of [main, editor]) {
    await b.switchToWindow(window);
    await until(b, async () => JSON.stringify(await look(b)) === '["light","de"]', "light and in German");
  }

  // The same dialog in the editor window, back to English.
  await openSettings(b, "languages");
  await (await byText(b, `${option("appearance.language")} label`, "English")).click();
  await press(b, say("button-ok"));
  speaks("en");
  await dialogClosed(b);
  await b.switchToWindow(main);
  await until(b, async () => JSON.stringify(await look(b)) === '["light","en"]', "in English again");
  await press(b, "Cancel");
  await dialogClosed(b);
});

test("a_project_option_is_one_step_of_undo", async () => {
  const b = app.browser;
  await switchTo(b, "main");
  const before = textOfFile(projectFile());
  await openSettings(b, "formatting");
  const readBack = option("write.read_back");
  await (await byText(b, `${readBack} button`, "This Project")).click();
  await b.$(`${readBack} input`).click();
  await byText(b, readBack, "are not checked for losses");
  await (await byText(b, `${option("write.missing_declarations")} button`, "This Project")).click();
  await (await byText(b, `${option("write.missing_declarations")} label`, "Add Without Asking")).click();
  await press(b, "OK");
  await dialogClosed(b);
  await fileHolds(b, projectFile(), (text) => /read_back\s*=\s*false/.test(text) && /missing_declarations\s*=\s*"add"/.test(text), "both options are set");
  await shortcut(b, [Key.Ctrl, "z"]);
  await until(b, () => textOfFile(projectFile()) === before, "the file is as it was");
});

test("flow_lists_change_names_in_the_tree_and_undo", async () => {
  const b = app.browser;
  await switchTo(b, "main");
  const before = textOfFile(projectFile());
  const shows = (name: string) => treeRow(b, "Classes", "CNC", name);
  /** Undoes one step from the tree: in the field of its filter, Ctrl+Z undoes what was typed. */
  const undo = async (shown: string) => {
    await (await shows(shown)).click();
    await shortcut(b, [Key.Ctrl, "z"]);
  };
  // The language of the interface, before that of the system.
  await shows("CNC machine");

  // A list that begins empty: the first language of the project's content.
  await openSettings(b, "languages");
  await (await byText(b, `${option("project.languages")} button`, "Add")).click();
  await b.$(`${option("project.languages")} input`).waitForDisplayed();
  await type(b, "de");
  await press(b, "OK");
  await dialogClosed(b);
  await shows("CNC-Maschine");

  // The sources of the names, taken over from the defaults into the project: the first one changes.
  await openSettings(b, "rendering");
  const names = option("rendering.names");
  await (await byText(b, `${names} button`, "This Project")).click();
  await b.$(`${names} select`).selectByAttribute("value", "Fragment");
  await press(b, "OK");
  await dialogClosed(b);
  await fileHolds(b, projectFile(), (text) => /names\s*=\s*\[\s*"fragment"/.test(text), "the fragment comes first");
  await undo("CNCMachine");
  await until(b, () => !/names\s*=/.test(textOfFile(projectFile()) ?? ""), "the sources are gone from the project");
  await undo("CNC-Maschine");
  await until(b, () => textOfFile(projectFile()) === before, "the file is as it was");
  await shows("CNC machine");
});

test("a_rule_and_a_suppression_change_with_one_undo", async () => {
  const b = app.browser;
  await switchTo(b, "main");
  const suppressions = join(app.project as string, ".noesis", "suppressions.toml");
  const had = textOfFile(suppressions);
  writeFileSync(suppressions, 'version = 1\n\n[[suppress]]\nrule = "prefix.unused"\nfile = "gone.ttl"\n');
  const read = () => [projectFile(), suppressions].map(textOfFile);
  const before = read();
  await openSettings(b, "inspections");
  const rules = option("diagnostics.rules");
  await (await byText(b, `${rules} button`, "This Project")).click();
  await b.$(`${rules} [role="treeitem"][data-key="rule:prefix.unused"] .name`).click();
  await b.$(`${rules} [data-rule="prefix.unused"] [role="combobox"]`).click();
  await b.$('[role="listbox"] [role="option"][data-value="Error"]').click();
  await (await byText(b, ".suppressed button", "Unsuppress")).click();
  await press(b, "OK");
  await dialogClosed(b);
  await fileHolds(b, projectFile(), (text) => /"?prefix\.unused"?\s*=\s*"Error"/.test(text), "the severity of the rule");
  expect(textOfFile(suppressions) ?? "").not.toContain("gone.ttl");
  await (await treeRow(b, "Classes", "CNC", "CNC machine")).click();
  await shortcut(b, [Key.Ctrl, "z"]);
  await until(b, () => JSON.stringify(read()) === JSON.stringify(before), "both files are as they were");
  if (had === null) rmSync(suppressions);
  else writeFileSync(suppressions, had);
});

test("the_text_selected_in_an_example_of_a_rule_is_that_of_its_file", async () => {
  const b = app.browser;
  await switchTo(b, "main");
  await openSettings(b, "inspections");
  const rules = option("diagnostics.rules");
  let empty = 0;
  // Two files with an empty line between, and lines with an indentation.
  for (const rule of ["project.import-cycle", "syntax.parse-error"]) {
    await b.$(`${rules} [role="treeitem"][data-key="rule:${rule}"] .name`).click();
    await b.$(`${rules} [data-rule="${rule}"] pre`).waitForDisplayed({ timeout: 10_000 });
    const texts = await b.execute((selector) => {
      const selection = getSelection()!;
      return [...document.querySelectorAll(selector)].map((pre) => {
        selection.selectAllChildren(pre);
        const selected = selection.toString();
        selection.removeAllRanges();
        return [selected, pre.textContent ?? ""];
      });
    }, `${rules} [data-rule="${rule}"] pre`);
    expect(texts.length, rule).toBe(2);
    for (const [selected, written] of texts) {
      // WebKit ends the last block with one more line break; nothing else may differ.
      expect([written, `${written}\n`], rule).toContain(selected);
      if (written.includes("\n\n")) empty++;
    }
  }
  expect(empty, "texts with an empty line").toBeGreaterThan(0);
  await press(b, "Cancel");
  await dialogClosed(b);
});

/** What has the focus: its text or what labels it, or its page or key of the settings. */
const focused = (b: Browser) =>
  b.execute(() => {
    const at = document.activeElement;
    if (at instanceof HTMLInputElement) return at.closest<HTMLElement>("[data-key]")?.dataset.key ?? at.placeholder;
    return at instanceof HTMLElement ? (at.dataset.page ?? at.innerText.trim()) : "";
  });

test("tab_goes_through_the_dialog_and_space_uses_its_controls", async () => {
  const b = app.browser;
  await switchTo(b, "main");
  const before = textOfFile(projectFile());
  await shortcut(b, [Key.Ctrl, Key.Alt, "s"]);
  await b.$('[role="dialog"] [data-page="formatting"]').waitForDisplayed({ timeout: 10_000 });
  const goes = async (keys: string[], to: string) => {
    await shortcut(b, keys);
    await until(b, async () => (await focused(b)) === to, `the focus on ${to}, not ${await focused(b)}`);
  };
  const checked = () => b.execute((selector) => document.querySelector<HTMLInputElement>(selector)?.checked, `${option("write.read_back")} input`);
  await until(b, async () => (await focused(b)) === "Search Settings", "the focus in the search");
  // Backwards past the first control it goes on at the last one, never behind the dialog.
  const last = await b.execute(() => [...document.querySelectorAll<HTMLElement>('[role="dialog"] button:not(:disabled)')].at(-1)!.innerText.trim());
  let back = 0;
  do {
    await shortcut(b, [Key.Shift, Key.Tab]);
    expect(await b.execute(() => document.querySelector('[role="dialog"]')!.contains(document.activeElement)), "the focus in the dialog").toBe(true);
  } while ((await focused(b)) !== last && ++back < 10);
  expect(await focused(b)).toBe(last);
  await b.$('[role="dialog"] input').click();
  await shortcut(b, [Key.Tab]);
  await goes([Key.End], "inspections");
  await goes([Key.Up], "imports");
  await goes([Key.Up], "formatting");
  await goes([Key.Tab], "write.read_back");
  await goes([Key.Tab], "For Me");
  await goes([Key.Tab], "This Project");
  await shortcut(b, [" "]);
  await b.$(`${option("write.read_back")} .layers button.on`).waitForExist();
  await goes([Key.Shift, Key.Tab], "For Me");
  await goes([Key.Shift, Key.Tab], "write.read_back");
  await shortcut(b, [" "]);
  await until(b, async () => (await checked()) === false, "the option is off");
  await goes([Key.Tab], "For Me");
  await goes([Key.Tab], "This Project");
  await goes([Key.Tab], "Learn More");
  await goes([Key.Tab], "Reset");
  await goes([" "], "write.read_back");
  expect(await checked()).toBe(true);
  await shortcut(b, [Key.Escape]);
  await dialogClosed(b);
  expect(textOfFile(projectFile())).toBe(before);
});

test("the_open_dialog_follows_the_settings_file", async () => {
  const b = app.browser;
  await switchTo(b, "main");
  await openSettings(b, "editor-general");
  const file = userFile();
  // As another program writes it: never half a file.
  writeFileSync(`${file}.writing`, `popups.tooltip = 1234\n${readFileSync(file, "utf8")}`);
  renameSync(`${file}.writing`, file);
  const field = b.$(`${option("popups.tooltip")} input`);
  await until(b, async () => (await field.getValue()) === "1234", "the value of the file shows");
  await press(b, "Cancel");
  await dialogClosed(b);
});

test("the_settings_file_opens_as_text_from_the_dialog", async () => {
  const b = app.browser;
  await switchTo(b, "main");
  await openSettings(b, "cache");
  await press(b, "Open Settings File");
  await dialogClosed(b);
  await until(b, async () => (await tabTitles(b)).some((t) => t.startsWith("settings.toml")), "a tab of settings.toml");
  await byText(b, ".cm-content", "language");
  expect(existsSync(userFile())).toBe(true);
});

test("unsaved_text_of_the_settings_file_and_the_dialog_lose_nothing_of_each_other", async () => {
  const b = app.browser;
  await switchTo(b, "main");
  await openSettings(b, "cache");
  await press(b, "Open Settings File");
  await dialogClosed(b);
  const editor = b.$(".cm-content");
  await editor.waitForDisplayed({ timeout: 10_000 });
  await byText(b, ".cm-content", "language");
  await editor.click();
  await shortcut(b, [Key.Ctrl, Key.End]);
  await type(b, "# mine");
  await openSettings(b, "cache");
  await b.$(`${option("cache.offline")} input`).click();
  await press(b, "OK");
  await dialogClosed(b);
  await fileHolds(b, userFile(), (text) => /offline\s*=\s*true/.test(text) && !text.includes("# mine"), "the dialog wrote its option only");
  expect(await textOf(await editor.getElement())).toContain("# mine");
  // Saving the text asks instead of writing over what the dialog wrote.
  await editor.click();
  await shortcut(b, [Key.Ctrl, "s"]);
  await (await dialogButton(b, "Reload")).waitForDisplayed();
  expect(textOfFile(userFile())).toMatch(/offline\s*=\s*true/);
  await press(b, "Cancel");
  await dialogClosed(b);
  expect(await textOf(await editor.getElement())).toContain("# mine");
  await shortcut(b, [Key.Ctrl, "s"]);
  await press(b, "Reload");
  await dialogClosed(b);
  await until(b, async () => /offline\s*=\s*true/.test(await textOf(await editor.getElement())), "the text of the file");
});

test("a_target_set_in_the_dialog_shows_in_the_metrics", async () => {
  const b = app.browser;
  await switchTo(b, "main");
  await openFromProject(b, "mfg-de.ttl");
  const pill = (targets: string) => b.$(`[role="table"] button[aria-label="${say("language-targets-are", { side: "Ontology", targets })}"]`);
  await pill(say("none")).waitForExist({ timeout: 30_000 });
  const before = textOfFile(projectFile());
  await openSettings(b, "project");
  await b.$(`${option("language.target")} [data-entry="ontologies/mfg-de.ttl"] td button`).click();
  // Tab goes round in the choice, so Escape closes it and never the dialog behind it.
  const inChoice = () => b.execute(() => document.querySelector(".tpop")?.contains(document.activeElement) ?? false);
  await until(b, inChoice, "the focus in the choice");
  await shortcut(b, [Key.Shift, Key.Tab]);
  expect(await inChoice()).toBe(true);
  await shortcut(b, [Key.Tab]);
  expect(await inChoice()).toBe(true);
  await shortcut(b, [Key.Escape]);
  await until(b, async () => !(await b.$(".tpop").isExisting()), "the choice closed by its key");
  expect(await b.$(option("language.target")).isExisting()).toBe(true);
  await b.$(`${option("language.target")} [data-entry="ontologies/mfg-de.ttl"] td button`).click();
  await (await byText(b, ".tpop button", "OWL 2 EL")).click();
  await b.$(".tpop .btn.pri").click();
  await until(b, async () => !(await b.$(".tpop").isExisting()), "the choice closed");
  expect(textOfFile(projectFile())).toBe(before);
  await press(b, "OK");
  await dialogClosed(b);
  await fileHolds(b, projectFile(), (text) => text.includes('file = "ontologies/mfg-de.ttl"') && /ontology\s*=\s*"EL"/.test(text), "the target is set");
  await pill("EL").waitForExist({ timeout: 30_000 });
  await shortcut(b, [Key.Ctrl, "z"]);
  await pill(say("none")).waitForExist({ timeout: 30_000 });
  expect(textOfFile(projectFile())).toBe(before);
});

test("flow_numbered_entities_with_a_range", async () => {
  const b = app.browser;
  await switchTo(b, "main");
  const localFile = join(app.project as string, ".noesis", "settings.local.toml");
  await openSettings(b, "new-entities");
  await b.$(`${option("new_entities.auto_id")} input`).click();
  for (const [key, text] of [
    ["new_entities.first_id", "ACME_0000001"],
    ["new_entities.id_range", "2000-2999"],
  ]) {
    const field = b.$(`${option(key)} input`);
    await field.waitForDisplayed({ timeout: 5_000 });
    await field.click();
    await type(b, text);
  }
  await press(b, "OK");
  await dialogClosed(b);
  await fileHolds(b, projectFile(), (text) => /first_id\s*=\s*"ACME_0000001"/.test(text) && !text.includes("id_range"), "the first ID for everybody");
  await fileHolds(b, localFile, (text) => /id_range\s*=\s*"2000-2999"/.test(text), "the range on this computer");

  /** Opens the dialog, waits until it shows the number `next`, and makes the entity `name` with it, or none. */
  const numbered = async (next: string, name: string | null) => {
    await mainMenu(b, "File", "file.new", "file.newEntity");
    const iri = b.$('[role="dialog"] input[aria-label="IRI"]');
    await until(b, async () => (await iri.getValue()).endsWith(`ACME_${next}`), `the number ${next}`);
    if (name === null) {
      await press(b, "Cancel");
    } else {
      await (await byLabel(b, "Name")).click();
      await type(b, name);
      await press(b, "Create");
    }
    await dialogClosed(b);
  };
  await numbered("0002000", "Numbered First");
  await numbered("0002001", "Numbered Second");
  await treeRow(b, "Classes", "Numbered Second", "Numbered Second");
  await mainMenu(b, "Edit", "edit.undo");
  await numbered("0002001", null);
  // Undo can close the new entity's tab and leave a text file with its own history active.
  await openEntity(b, "Classes", "Numbered First");
  await mainMenu(b, "Edit", "edit.redo");
  await numbered("0002002", null);
  await treeRow(b, "Classes", "Numbered Second", "Numbered Second");
});
