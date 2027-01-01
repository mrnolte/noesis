// The dialogs of the project window: a new entity, moving and deleting a row, a new and a
// deleted file.

import { existsSync } from "node:fs";
import { join } from "node:path";
import { afterAll, beforeAll, expect, test } from "vitest";
import { type App, startApp } from "../support/app";
import { annotation, annotationRow, openEntity, toolButton, treeRow } from "../support/project";
import { byLabel, byText, choose, contextMenu, dialogButton, dialogClosed, Key, mainMenu, shortcut, switchTo, textOf, type, until } from "../support/ui";

let app: App;
beforeAll(async () => {
  app = await startApp({ project: "acme-mfg" });
});
afterAll(async () => {
  await app?.close();
});

test("flow_new_entity", async () => {
  const b = app.browser;
  await switchTo(b, "main");
  await mainMenu(b, "File", "file.new", "file.newEntity");
  await (await byLabel(b, "Name")).click();
  await type(b, "Flow Test Class");
  await (await dialogButton(b, "Create")).click();
  await dialogClosed(b);
  await treeRow(b, "Classes", "Flow Test", "Flow Test Class");
});

test("flow_move_and_delete", async () => {
  const b = app.browser;
  await switchTo(b, "main");
  await openEntity(b, "Classes", "Machine", "Maschine");

  // The English label moves from `mfg` to `mfg-de`: its row then names that ontology.
  const row = await annotationRow(b, "label", "machine");
  expect(await textOf(row)).toContain("mfg");
  await contextMenu(b, row);
  await choose(b, "axioms.move");
  await (await byText(b, '[role="listbox"][aria-label="Target Ontology"] [role="option"]', "mfg-de")).click();
  await (await dialogButton(b, "Move")).click();
  await until(b, async () => (await textOf(await annotationRow(b, "label", "machine"))).includes("mfg-de"), "row moved to mfg-de");

  // The German alternative label is deleted (Del on the row).
  const alt = await annotationRow(b, "altLabel", "Anlage");
  await alt.click();
  await shortcut(b, [Key.Delete]);
  await until(b, async () => !(await b.$(annotation("altLabel", "Anlage")).isExisting()), "row deleted");
});

test("flow_new_and_delete_file", async () => {
  const b = app.browser;
  await switchTo(b, "main");
  const file = join(app.project as string, "flow-test.ttl");

  await (await toolButton(b, "Project", "New…")).click();
  await choose(b, "file.newOntology");
  await (await byLabel(b, "Name")).click();
  await type(b, "flow-test");
  await (await dialogButton(b, "Create")).click();
  await until(b, () => existsSync(file), "file created");
  await dialogClosed(b);

  const row = await treeRow(b, "Project", "flow-test", "flow-test.ttl");
  await contextMenu(b, row);
  await choose(b, "tree.delete");
  await (await dialogButton(b, "Delete")).click();
  await until(b, () => !existsSync(file), "file deleted");
});
