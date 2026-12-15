// Flow „Ontologie bearbeiten“: open an ontology, add an annotation over the context
// menu, edit a field, undo and redo, save with Ctrl+S and find the change in the file.

import { join } from "node:path";
import { afterAll, beforeAll, test } from "vitest";
import { type App, startApp } from "../support/app";
import { openFromProject } from "../support/project";
import { byLabel, choose, contextMenu, fileHolds, Key, mainMenu, shortcut, switchTo, type, until } from "../support/ui";

let app: App;
beforeAll(async () => {
  app = await startApp({ project: "acme-mfg" });
});
afterAll(async () => {
  await app?.close();
});

test("flow_edit_ontology", async () => {
  const b = app.browser;
  const file = join(app.project as string, "ontologies", "mfg-de.ttl");
  await switchTo(b, "main");
  await openFromProject(b, "mfg-de.ttl");

  // An annotation on the annotation `owl:versionInfo`, over the row's context menu.
  await contextMenu(b, await byLabel(b, "owl:versionInfo 2.3.0", "group"));
  await choose(b, "row.annotate");
  await until(b, async () => (await b.execute(() => document.activeElement?.getAttribute("aria-label"))) === "Annotation Property", "property field focused");
  await type(b, "rdfs:comment");
  await shortcut(b, [Key.Enter]);
  await until(b, async () => (await b.execute(() => document.activeElement?.getAttribute("aria-label"))) === "Annotation Value", "value field focused");
  await type(b, "Checked by the flow test");
  await shortcut(b, [Key.Enter]);
  await byLabel(b, "rdfs:comment Checked by the flow test", "group");

  // A field: the version info.
  const value = await b.$('[role="group"][aria-label="owl:versionInfo 2.3.0"] [aria-label="Edit Annotation Value"]');
  await value.click();
  await shortcut(b, [Key.Ctrl, "a"]);
  await type(b, "2.3.1");
  await shortcut(b, [Key.Enter]);
  await byLabel(b, "owl:versionInfo 2.3.1", "group");

  // Undo takes the field back, Redo brings it again.
  await shortcut(b, [Key.Ctrl, "z"]);
  await byLabel(b, "owl:versionInfo 2.3.0", "group");
  await mainMenu(b, "Edit", "edit.redo");
  await byLabel(b, "owl:versionInfo 2.3.1", "group");

  await shortcut(b, [Key.Ctrl, "s"]);
  await fileHolds(b, file, (text) => text.includes('"2.3.1"') && text.includes("Checked by the flow test"), "saved");
});
