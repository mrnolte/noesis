// Changes on disk and project switches while the app runs: a question about a file changed on disk goes when the file
// is as it was and asks again for a newer version only; a quick fix whose preview no longer holds when it is applied
// changes nothing; undo after a project switch takes back the step of the open project only. Each test starts its own
// app, as they need their own settings or a second project; saving on focus loss is off in all of them, so that only
// the saves a test makes write files.

import { existsSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "vitest";
import { startApp } from "../support/app";
import { openFromProject, toolButton, treeRow } from "../support/project";
import { actionItem, byLabel, byText, choose, chooseIn, contextMenu, dialogButton, fileHolds, Key, mainMenu, shortcut, switchTo, textOf, type, until } from "../support/ui";

const SETTINGS = "[save]\non_focus_loss = false\n";
const CHANGED = '[role="dialog"][aria-label$="Changed on Disk"]';

/** Replaces `file` by `text` as another program that writes atomically does: the watcher never sees half a file. */
function writeOver(file: string, text: string) {
  writeFileSync(`${file}.writing`, text);
  renameSync(`${file}.writing`, file);
}

test("a_question_about_a_file_changed_on_disk_goes_with_the_change_and_asks_again_only_for_a_newer_version", async () => {
  const app = await startApp({ project: "acme-mfg", settings: SETTINGS });
  try {
    const b = app.browser;
    const file = join(app.project as string, "ontologies", "mfg-de.ttl");
    const base = readFileSync(file, "utf8");
    await switchTo(b, "main");
    await openFromProject(b, "mfg-de.ttl");
    // Unsaved input in the document.
    const value = await b.$('[role="group"][aria-label="owl:versionInfo 2.3.0"] [aria-label="Edit Annotation Value"]');
    await value.click();
    await shortcut(b, [Key.Ctrl, "a"]);
    await type(b, "2.3.1");
    await shortcut(b, [Key.Enter]);
    await byLabel(b, "owl:versionInfo 2.3.1", "group");

    const shown = () => b.$(CHANGED).isExisting();
    const keepMine = async () => {
      await (await byText(b, `${CHANGED} button`, "Keep Mine (Overwrite File on Save)")).click();
      await until(b, async () => !(await shown()), "kept mine");
    };
    // Changed on disk: asked. Back as it was: nothing to ask any more.
    writeOver(file, `${base}\n# changed by another program\n`);
    await until(b, shown, "asked about the change on disk");
    writeOver(file, base);
    await until(b, async () => !(await shown()), "the question went with the change");

    // Changed again: asked. Keeping mine takes the version seen: not asked about it again, only about a newer one.
    writeOver(file, `${base}\n# changed once more\n`);
    await until(b, shown, "asked about the second change");
    await keepMine();
    await b.pause(3_000);
    expect(await shown(), "asked again about the version kept").toBe(false);
    writeOver(file, `${base}\n# and a third time\n`);
    await until(b, shown, "asked about the newer version");
    await keepMine();

    // Saving writes mine over theirs, and that write is no change of another program.
    await shortcut(b, [Key.Ctrl, "s"]);
    await fileHolds(b, file, (text) => text.includes('"2.3.1"') && !text.includes("and a third time"), "mine saved over theirs");
    await b.pause(3_000);
    expect(await shown(), "asked about the own save").toBe(false);
  } finally {
    await app.close();
  }
});

test("a_quick_fix_gone_before_it_is_applied_changes_nothing", async () => {
  const app = await startApp({ project: "acme-mfg", settings: SETTINGS });
  try {
    const b = app.browser;
    const file = join(app.project as string, "ontologies", "mfg.ttl");
    const problem = "controls has no inverse";
    await switchTo(b, "main");
    await openFromProject(b, "mfg.ttl");
    await contextMenu(b, await treeRow(b, "Problems", "controls", problem));
    await chooseIn(b, "problem.fixes", "Create Inverse");
    const dialog = b.$('[role="dialog"]');
    await dialog.waitForDisplayed({ timeout: 10_000, timeoutMsg: "no preview dialog" });

    // Meanwhile another program gives the property an inverse: once the app has read it, the fix shown no longer fits.
    const theirs = `${readFileSync(file, "utf8")}\n:controls owl:inverseOf :componentOf .\n`;
    writeOver(file, theirs);
    const rows = '[role="tree"][aria-label="Problems"] [role="treeitem"]';
    await until(b, async () => !(await b.$$(rows).map((row) => textOf(row))).some((text) => text.includes(problem)), "the problem is gone");
    await (await dialogButton(b, "Apply")).click();
    await byText(b, ".balloon", "Quick Fix No Longer Offered");

    // Nothing was changed: no step to undo, and saving leaves the file as the other program wrote it.
    await mainMenu(b, "Edit");
    expect(await (await actionItem(b, "edit.undo")).getAttribute("aria-disabled"), "a step to undo").toBe("true");
    await shortcut(b, [Key.Escape]);
    await shortcut(b, [Key.Ctrl, "s"]);
    await b.pause(2_000);
    expect(readFileSync(file, "utf8")).toBe(theirs);
  } finally {
    await app.close();
  }
});

test("undo_after_a_project_switch_takes_back_only_the_open_projects_step", async () => {
  const app = await startApp({ project: "acme-mfg", recent: "acme-mfg", settings: SETTINGS });
  try {
    const b = app.browser;
    const inFirst = join(app.project as string, "made-in-project.ttl");
    const inSecond = join(app.recent as string, "made-in-project.ttl");
    // A file only the second project has, to know when its tree shows.
    writeFileSync(join(app.recent as string, "second-project.md"), "# Second\n");
    const makeFile = async () => {
      await (await toolButton(b, "Project", "New…")).click();
      await choose(b, "file.newOntology");
      await (await byLabel(b, "Name")).click();
      await type(b, "made-in-project");
      await (await dialogButton(b, "Create")).click();
    };
    await switchTo(b, "main");
    await makeFile();
    await until(b, () => existsSync(inFirst), "file made in the first project");

    await mainMenu(b, "File", "file.recent");
    await chooseIn(b, "file.recent", "recent");
    await (await byText(b, '[role="dialog"] button', "This Window")).click();
    await switchTo(b, "main");
    await treeRow(b, "Project", "second-project", "second-project.md");
    await makeFile();
    await until(b, () => existsSync(inSecond), "file made in the second project");

    // Undo takes back the step of this project; undoing once more cannot reach the step of the first one.
    await mainMenu(b, "Edit", "edit.undo");
    await until(b, () => !existsSync(inSecond), "the second project's step undone");
    await (await treeRow(b, "Project", "second-project", "second-project.md")).click();
    await shortcut(b, [Key.Ctrl, "z"]);
    await b.pause(3_000);
    expect(existsSync(inFirst), "the first project's file").toBe(true);
    expect(existsSync(inSecond), "the second project's file").toBe(false);
  } finally {
    await app.close();
  }
});
