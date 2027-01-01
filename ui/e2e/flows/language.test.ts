// The Language window follows the model: a violation typed in the source shows, goes with undo, comes back with redo,
// and leads to its axiom.

import { afterAll, beforeAll, test } from "vitest";
import { type App, startApp } from "../support/app";
import { annotationRow, openFromProject, showTool } from "../support/project";
import { Key, shortcut, switchTo, textOf, type, until } from "../support/ui";

let app: App;
beforeAll(async () => {
  app = await startApp({ project: "acme-mfg" });
});
afterAll(async () => {
  await app?.close();
});

const RDFS = "http://www.w3.org/2000/01/rdf-schema#";
const owl = (name: string) => `<http://www.w3.org/2002/07/owl#${name}>`;

test("flow_language_window_follows_the_model", async () => {
  const b = app.browser;
  await switchTo(b, "main");
  await openFromProject(b, "mfg-de.ttl");
  await annotationRow(b, "versionInfo", "2.3.0");

  await shortcut(b, [Key.Ctrl, Key.Alt, "e"]);
  const source = b.$(".cm-content");
  await source.waitForDisplayed({ timeout: 10_000 });
  await source.click();
  await shortcut(b, [Key.Ctrl, Key.End]);
  await shortcut(b, [Key.Enter]);
  // OWL 2 EL has no universal restriction.
  await type(
    b,
    `<urn:flow:p> a ${owl("ObjectProperty")} . <urn:flow:A> a ${owl("Class")} ; <${RDFS}subClassOf> ` +
      `[ a ${owl("Restriction")} ; ${owl("onProperty")} <urn:flow:p> ; ${owl("allValuesFrom")} <urn:flow:A> ] .`,
  );

  await showTool(b, "Language");
  const pane = b.$('section[aria-label="Language"]');
  const profile = pane.$('[data-tab="EL"]');
  await profile.waitForDisplayed({ timeout: 30_000 });
  await profile.click();
  const shown = async () => (await textOf(await pane.getElement())).includes("urn:flow:p");
  await until(b, shown, "the violation shows");

  await source.click();
  await shortcut(b, [Key.Ctrl, "z"]);
  await until(b, async () => !(await shown()), "the violation went with undo");
  await shortcut(b, [Key.Ctrl, "y"]);
  await until(b, shown, "the violation is back with redo");

  let item: WebdriverIO.Element | undefined;
  await until(
    b,
    async () => {
      for (const row of await pane.$$('[role="treeitem"]').getElements()) {
        if ((await textOf(row)).includes("urn:flow:p")) item = row;
      }
      return item !== undefined;
    },
    "the violation is a row",
  );
  await item?.doubleClick();
  await until(
    b,
    async () => {
      const cell = b.$(".editor .cell.focused");
      return (await cell.isExisting()) && (await textOf(await cell.getElement())).includes("urn:flow:p");
    },
    "the view shows the axiom",
  );
});
