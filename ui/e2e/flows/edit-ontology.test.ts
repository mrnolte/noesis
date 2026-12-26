// Flow „Ontologie bearbeiten“: open an ontology, add an annotation over the context
// menu, edit a field, undo and redo, save with Ctrl+S and find the change in the file.

import { join } from "node:path";
import { afterAll, beforeAll, expect, test } from "vitest";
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

test("the_keyboard_goes_on_after_a_field_a_deleted_row_and_a_new_prefix", async () => {
  const b = app.browser;
  await switchTo(b, "main");
  await openFromProject(b, "mfg-de.ttl");
  /** The item of the view with the focus. */
  const focused = () => b.execute(() => document.activeElement?.getAttribute("data-focus") ?? null);
  const label = () => b.execute(() => document.activeElement?.getAttribute("aria-label") ?? "");
  const has = async (what: string, check: (key: string) => boolean) => until(b, async () => check((await focused()) ?? ""), what);

  // Escape in a field, then the arrow keys go on from its row.
  await (await b.$('[role="group"][aria-label^="owl:versionInfo"] [aria-label="Edit Annotation Value"]')).click();
  await shortcut(b, [Key.Escape]);
  await has("the row after Escape", (key) => key.startsWith("r:"));
  const row = await focused();
  await shortcut(b, [Key.Up]);
  await has("the row above", (key) => key !== "" && key !== row);
  await shortcut(b, [Key.Down]);
  await has("the row again", (key) => key === row);

  // Escape in the property of a new annotation ends it, and nothing takes the focus back.
  await contextMenu(b, await byLabel(b, "owl:versionInfo 2.3.1", "group"));
  await choose(b, "row.annotate");
  await until(b, async () => (await label()) === "Annotation Property", "property field focused");
  await shortcut(b, [Key.Escape]);
  await until(b, async () => !(await b.$('[aria-label="Annotation Property"][contenteditable]').isExisting()), "no field left");
  await has("a row after the new annotation", (key) => key !== "");

  // A new prefix has the focus; Delete takes it away and the next one has it.
  // Only the rows in sight are in the page.
  const add = b.$('[aria-label="Add Prefixes"]');
  await until(b, async () => {
    if (await add.isExisting()) return true;
    await b.execute(() => document.querySelector(".editor .viewport")?.scrollBy(0, 200));
    return false;
  }, "the prefixes are in sight");
  // The button accepts pointer events only while its heading is hovered.
  const heading = add.parentElement();
  await heading.scrollIntoView({ block: "center" });
  await heading.moveTo();
  await add.waitForDisplayed();
  await add.click();
  await until(b, async () => (await label()) === "Prefix Name", "name field focused");
  await type(b, "flowtest");
  await shortcut(b, [Key.Enter]);
  await until(b, async () => (await label()) === "Prefix Namespace", "namespace field focused");
  await type(b, "http://flow.example/");
  await shortcut(b, [Key.Enter]);
  await has("the new prefix", (key) => key === "p:flowtest");
  await shortcut(b, [Key.Delete]);
  await has("a neighbor of the deleted prefix", (key) => key.startsWith("p:") && key !== "p:flowtest");
  expect(await b.$('[data-key="p:flowtest"]').isExisting()).toBe(false);
});
