// Files and folders that come from the system: chosen in its open dialog, or dragged into the window.

import { existsSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "vitest";
import { type App, withApp } from "../../support/app";
import { answerOpenDialog, dropFiles } from "../../support/native";
import { tabTitles } from "../../support/project";
import { byText, dialogButton, dialogClosed, Key, shortcut, switchTo, until, windowsOf } from "../../support/ui";

/** The heading of the dialog of the app that shows. */
async function question(app: App, text: string) {
  await byText(app.browser, '[role="dialog"]', text, 15_000);
}

test.skipIf(process.platform !== "win32")("the_open_dialog_of_the_system_gives_a_folder_a_file_or_nothing", async () => {
  await withApp({ project: "acme-mfg", recent: "pizza" }, async (app) => {
    const b = app.browser;
    await switchTo(b, "main");
    await shortcut(b, [Key.Ctrl, "o"]);
    answerOpenDialog(app, "cancel");
    expect(await b.$('[role="dialog"]').isExisting()).toBe(false);
    expect(await tabTitles(b)).toEqual(["mfg-de"]);

    await shortcut(b, [Key.Ctrl, "o"]);
    answerOpenDialog(app, { folder: app.recent! });
    await question(app, "Open recent");
    await (await dialogButton(b, "Cancel")).click();
    await dialogClosed(b);

    await shortcut(b, [Key.Ctrl, "o"]);
    answerOpenDialog(app, { file: join(app.recent!, "pizza.ttl") });
    await question(app, "Open pizza.ttl");
    await (await dialogButton(b, "This Window")).click();
    await b.$('[role="tab"][title*="pizza"], [role="tab"]').waitForExist({ timeout: 60_000 });
    await until(b, async () => (await tabTitles(b)).some((title) => title.includes("pizza")), "the ontology of the file is open", 60_000);
  });
});

test("a_file_and_a_folder_dragged_in_ask_and_open", async () => {
  await withApp({ project: "acme-mfg", recent: "pizza" }, async (app) => {
    const b = app.browser;
    await switchTo(b, "main");
    const before = readdirSync(app.project!);
    const file = join(app.recent!, "pizza.ttl");

    await dropFiles(b, [file], ".editor");
    await question(app, "Open pizza.ttl");
    await (await dialogButton(b, "Cancel")).click();
    await dialogClosed(b);
    expect(readdirSync(app.project!)).toEqual(before);

    await dropFiles(b, [file], ".editor");
    await question(app, "Open pizza.ttl");
    await (await dialogButton(b, "Copy into Project")).click();
    await until(b, async () => (await tabTitles(b)).some((title) => title.includes("pizza")), "the copy is open", 30_000);
    expect(existsSync(join(app.project!, "pizza.ttl"))).toBe(true);
    expect(existsSync(file)).toBe(true);

    await dropFiles(b, [app.recent!], ".editor");
    await question(app, "Open recent");
    await (await dialogButton(b, "New Window")).click();
    await until(b, async () => (await windowsOf(b, "main")).length === 2, "the folder is open in a window of its own", 60_000);
  });
});
