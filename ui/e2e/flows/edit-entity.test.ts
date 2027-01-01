// Flow „Entity bearbeiten“: open an entity from the Entities tree, edit a row, save,
// find the change in the file.

import { join } from "node:path";
import { afterAll, beforeAll, test } from "vitest";
import { type App, startApp } from "../support/app";
import { annotationRow, openEntity } from "../support/project";
import { fileHolds, Key, shortcut, switchTo, type } from "../support/ui";

let app: App;
beforeAll(async () => {
  app = await startApp({ project: "acme-mfg" });
});
afterAll(async () => {
  await app?.close();
});

test("flow_edit_entity", async () => {
  const b = app.browser;
  await switchTo(b, "main");
  await openEntity(b, "Classes", "Machine", "Maschine");

  const row = await annotationRow(b, "label", "machine");
  await row.$('[aria-label="Edit Annotation Value"]').click();
  await shortcut(b, [Key.Ctrl, "a"]);
  await type(b, "machine (edited)");
  await shortcut(b, [Key.Enter]);
  await annotationRow(b, "label", "machine (edited)");

  await shortcut(b, [Key.Ctrl, "s"]);
  await fileHolds(b, join(app.project as string, "ontologies", "mfg.ttl"), (text) => text.includes('"machine (edited)"@en'), "label saved");
});
