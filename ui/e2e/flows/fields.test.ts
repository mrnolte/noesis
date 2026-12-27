// Fields of a view left while the answer to their text is out: each text reaches what it was typed for, though the
// annotations of an axiom change places and the tab goes on to another entity. Saving and closing take what is typed
// in an open field with them. Saving on focus loss is off, so that only the saves a test makes write files.

import { readFileSync, renameSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "vitest";
import { type App, withApp } from "../support/app";
import { openEntity, treeRow } from "../support/project";
import { byLabel, dialogButton, dialogClosed, fileHolds, Key, mainMenu, shortcut, switchTo, textOf, type, until } from "../support/ui";

type Browser = WebdriverIO.Browser;

const OPTIONS = { project: "acme-mfg", settings: "[save]\non_focus_loss = false\nafter_idle = false\n" } as const;
const QUESTION = '[role="dialog"][aria-label$="Has Unsaved Changes"]';
const mfg = (app: App) => join(app.project as string, "ontologies", "mfg.ttl");

/** Puts `text` in the open field in place of what it holds, and whatever `then` clicks, before the core can answer. */
async function typeAnd(b: Browser, texts: string[], then: string | null) {
  await b.execute(
    (texts: string[], then: string | null) => {
      const field = document.activeElement as HTMLElement;
      texts.forEach((text, i) => {
        // Enter sends the text before; the field stays until the answer.
        if (i > 0) field.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
        document.execCommand("selectAll");
        document.execCommand("insertText", false, text);
      });
      if (then !== null) document.querySelector<HTMLElement>(then)!.click();
    },
    texts,
    then,
  );
}

const editing = (b: Browser) => until(b, () => b.execute(() => document.activeElement?.hasAttribute("contenteditable") ?? false), "a field is open");

/** The view of Machine with two annotations of its superclass from the file, „alpha“ before „beta“: their rows. */
async function twoAnnotations(app: App) {
  const b = app.browser;
  await switchTo(b, "main");
  await openEntity(b, "Classes", "Machine", "Maschine");
  const annotated =
    "\n[ rdf:type owl:Axiom ;\n  owl:annotatedSource :Machine ;\n  owl:annotatedProperty rdfs:subClassOf ;\n  owl:annotatedTarget :Asset ;\n" +
    '  rdfs:comment "alpha"@de , "beta"@en\n] .\n';
  writeFileSync(`${mfg(app)}.writing`, readFileSync(mfg(app), "utf8") + annotated);
  renameSync(`${mfg(app)}.writing`, mfg(app));
  const count = b.$('[role="group"][aria-label="Asset"] .kids');
  await count.waitForDisplayed({ timeout: 15_000, timeoutMsg: "the annotations from the file do not show" });
  await count.click();
  const first = await byLabel(b, "rdfs:comment alpha", "group");
  const second = await byLabel(b, "rdfs:comment beta", "group");
  await b.execute((row: HTMLElement) => row.setAttribute("data-first", ""), first as unknown as HTMLElement);
  await b.execute((row: HTMLElement) => row.setAttribute("data-second", ""), second as unknown as HTMLElement);
  await first.$('[aria-label="Edit Annotation Value"]').click();
  await editing(b);
}

/** The comments in the view, from top to bottom. */
const comments = (b: Browser) =>
  b.execute(() => [...document.querySelectorAll('[role="group"][aria-label^="rdfs:comment "]')].map((row) => row.getAttribute("aria-label")?.slice("rdfs:comment ".length)));

test("a_field_opened_before_its_neighbour_moved_edits_its_own_annotation", async () => {
  await withApp(OPTIONS, async (app) => {
    const b = app.browser;
    await twoAnnotations(app);
    await typeAnd(b, ["zeta"], '[data-second] [aria-label="Edit Annotation Value"]');
    await byLabel(b, "rdfs:comment zeta", "group");
    await editing(b);
    await until(b, () => b.execute(() => document.activeElement?.textContent === "beta"), "the second field");
    expect(await textOf(await b.$(".edhint").getElement()), "compared with its neighbour").not.toContain("Changed");
    await typeAnd(b, ["beta, better"], null);
    await shortcut(b, [Key.Enter]);
    await byLabel(b, "rdfs:comment beta, better", "group");
    await shortcut(b, [Key.Ctrl, "s"]);
    await fileHolds(b, mfg(app), (text) => text.includes('"zeta"@de') && text.includes('"beta, better"@en'), "each text in its own language");
    expect(readFileSync(mfg(app), "utf8")).not.toMatch(/"alpha"|"beta"/);
  });
});

test("a_popup_opened_before_the_annotations_changed_places_is_for_its_own", async () => {
  await withApp(OPTIONS, async (app) => {
    const b = app.browser;
    const swapped = () => until(b, async () => (await comments(b)).join() === "beta,zeta", "the changed annotation moved behind the other");
    await twoAnnotations(app);
    // Beside the field just changed: its popup opens before the answer and stays open while the rows change places.
    await typeAnd(b, ["zeta"], "[data-first] .tcell button");
    await swapped();
    await (await byLabel(b, "Other Language Tag")).click();
    await type(b, "fr");
    await shortcut(b, [Key.Enter]);
    await until(b, () => b.execute(() => document.querySelector('[aria-label="rdfs:comment zeta"] .tcell')?.textContent?.includes("@fr") ?? false), "the changed one is French");
    await shortcut(b, [Key.Ctrl, "s"]);
    await fileHolds(b, mfg(app), (text) => text.includes('"zeta"@fr') && text.includes('"beta"@en'), "the other one stays English");
  });
});

test("after_enter_the_focus_goes_with_the_annotation_that_moved", async () => {
  await withApp(OPTIONS, async (app) => {
    const b = app.browser;
    await twoAnnotations(app);
    await typeAnd(b, ["zeta"], null);
    await shortcut(b, [Key.Enter]);
    await until(b, async () => (await comments(b)).join() === "beta,zeta", "the changed annotation moved behind the other");
    await until(b, () => b.execute(() => document.activeElement?.querySelector('[aria-label="rdfs:comment zeta"]') !== null), "the focus is on the changed one");
    await shortcut(b, [Key.Delete]);
    await until(b, async () => (await comments(b)).join() === "beta", "the changed one is deleted");
    // Undone, it is there again; the focus stayed where Delete put it.
    await shortcut(b, [Key.Ctrl, "z"]);
    await until(b, async () => (await comments(b)).join() === "beta,zeta", "the deleted one is back");
    // The change undone too, the row moves back.
    await shortcut(b, [Key.Ctrl, "z"]);
    await until(b, async () => (await comments(b)).join() === "alpha,beta", "the change is undone");
  });
});

test("what_is_typed_on_in_a_new_row_stays_with_its_entity_when_the_tab_shows_another", async () => {
  await withApp({ ...OPTIONS, settings: `${OPTIONS.settings}[editor]\npreview_on_select = true\n` }, async (app) => {
    const b = app.browser;
    await switchTo(b, "main");
    // The preview tab shows what is selected in the tree.
    const shows = (name: string) =>
      until(b, () => b.execute((name: string) => document.querySelector(`.editor [role="tree"][aria-label="${name}"]`) !== null, name), `the view of ${name}`);
    await (await treeRow(b, "Classes", "Machine", "Maschine")).click();
    await shows("Maschine");
    const other = await treeRow(b, "Classes", "Component", "Komponente");
    await b.execute((row: HTMLElement) => row.setAttribute("data-other", ""), other as unknown as HTMLElement);
    await b.execute(() => document.querySelector<HTMLElement>('[data-key="g:class.subClassOf"] .add')!.click());
    await editing(b);
    await typeAnd(b, ["hasComponent some Sensor", "hasComponent some Controller"], "[data-other] .tmain");
    await shows("Komponente");
    await shortcut(b, [Key.Ctrl, "s"]);
    // The statements about `name` in the current ontology, to which new axioms go.
    const file = join(app.project as string, "ontologies", "mfg-de.ttl");
    const about = (text: string, name: string) => text.split(new RegExp(`^:${name} `, "m")).slice(1).map((rest) => rest.split(/ \.\r?$/m)[0]).join("\n");
    const added = (text: string, name: string) => about(text, "Machine").includes(`owl:someValuesFrom :${name}`);
    await fileHolds(b, file, (text) => added(text, "Controller"), "the last text added to the first entity");
    // It changed what the first one had made: one entry, not two.
    expect(added(readFileSync(file, "utf8"), "Sensor"), "the first text stayed beside it").toBe(false);
    expect(about(readFileSync(file, "utf8"), "Component"), "nothing added to the other").not.toContain("owl:someValuesFrom");
  });
});

test("closing_the_project_saves_what_is_typed_in_an_open_field", async () => {
  await withApp(OPTIONS, async (app) => {
    const b = app.browser;
    await switchTo(b, "main");
    await openEntity(b, "Classes", "Machine", "Maschine");
    await (await b.$('[role="group"][aria-label="skos:altLabel equipment"] [aria-label="Edit Annotation Value"]')).click();
    await shortcut(b, [Key.Ctrl, "a"]);
    await type(b, "typed before closing");
    await (await byLabel(b, "Close Window")).click();
    await b.$(QUESTION).waitForExist({ timeout: 15_000, timeoutMsg: "no question about the text of the field" });
    expect(await textOf(await b.$(QUESTION).getElement())).toContain("mfg.ttl");
    await (await dialogButton(b, "Cancel")).click();
    await dialogClosed(b);
    await byLabel(b, "skos:altLabel typed before closing", "group");
    await mainMenu(b, "File", "file.closeProject");
    await b.$(QUESTION).waitForExist({ timeout: 15_000 });
    await (await dialogButton(b, "Save All")).click();
    await fileHolds(b, mfg(app), (text) => text.includes('"typed before closing"@en'), "saved");
  });
});
