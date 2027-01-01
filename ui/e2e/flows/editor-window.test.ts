// Editor windows: the dialogs of the view, a quick fix with an input, one with a preview, F2; the same steps as in the
// project window (`dialogs`, `quickfix`).

import { afterAll, afterEach, beforeAll, expect, test } from "vitest";
import { type App, startApp } from "../support/app";
import { annotation, leaveFocusMode, openEntity } from "../support/project";
import { byLabel, byText, choose, contextMenu, dialogClosed, dismiss, Key, shortcut, switchTo, switchToShowing, textOf, until } from "../support/ui";

// Three views, each in an editor window of its own: Machine has a label to move and two counted problems for F2
// („Replace with speicherprogrammierbare Steuerung“), QualityStandard has no comment (a fix with an input, Info),
// controls has no inverse (a fix with a preview of two axioms, Info).
const MACHINE = { tool: "Classes", text: "Machine", label: "Maschine", iri: "https://w3id.org/acme/mfg#Machine" };
const QUALITY = { tool: "Classes", text: "QualityStandard", label: "QualityStandard", iri: "https://w3id.org/acme/qa#QualityStandard" };
const CONTROLS = { tool: "Object Properties", text: "controls", label: "steuert", iri: "https://w3id.org/acme/mfg#controls" };
type Entity = typeof MACHINE;

const view = (e: Entity) => `[role="tree"][aria-label="${e.label}"]`;

let app: App;
beforeAll(async () => {
  app = await startApp({ project: "acme-mfg" });
  const b = app.browser;
  for (const e of [MACHINE, QUALITY, CONTROLS]) {
    await switchTo(b, "main");
    await openEntity(b, e.tool, e.text, e.label);
    await leaveFocusMode(b);
    await (await byLabel(b, "Tab Actions")).click();
    await choose(b, "tab.moveToNewWindow");
    await switchToShowing(b, "editor", view(e));
    await byText(b, `${view(e)} *`, e.iri);
  }
});
afterAll(async () => {
  await app?.close();
});
// A dialog or menu one test opened must not block the next (× closes a dialog, a click beside closes a menu).
afterEach(async () => {
  const b = app.browser;
  const dialog = b.$('[role="dialog"]');
  if (await dialog.isExisting()) {
    await dialog.$('button[aria-label="Close"]').click();
    await dialogClosed(b);
  }
  await dismiss(b);
});

/** The editor window of `e`, with no menu open. */
async function editorOf(b: WebdriverIO.Browser, e: Entity) {
  await switchToShowing(b, "editor", view(e));
  await dismiss(b);
}
const dialog = (b: WebdriverIO.Browser, title: string) =>
  b.$(`[role="dialog"][aria-label^="${title}"]`).waitForDisplayed({ timeout: 5_000, timeoutMsg: `no dialog "${title}"` });

test("editor_window_underlines_problems_like_the_project_window", async () => {
  const b = app.browser;
  /** How the marked elements of the view are drawn. */
  const styles = () =>
    b.execute((tree: string) => {
      const marked = [...document.querySelectorAll(`${tree} [class*="sq-"]`)];
      return marked.map((e) => {
        const shown = getComputedStyle(e);
        return [[...e.classList].filter((c) => c.startsWith("sq-")).join(" "), shown.textDecorationLine, shown.textDecorationStyle, getComputedStyle(e, "::after").position];
      });
    }, view(MACHINE));
  await editorOf(b, MACHINE);
  await until(b, async () => (await styles()).length > 0, "marks in the editor window");
  const own = await styles();
  for (const [classes, line] of own) expect(line, classes).toBe("underline");
  await switchTo(b, "main");
  await openEntity(b, MACHINE.tool, MACHINE.text, MACHINE.label);
  await until(b, async () => (await styles()).length === own.length, "the same marks in the project window");
  expect(await styles()).toEqual(own);
});

test("editor_window_new_subclass_dialog", async () => {
  const b = app.browser;
  await editorOf(b, MACHINE);
  await contextMenu(b, await byText(b, `${view(MACHINE)} *`, MACHINE.iri));
  await choose(b, "entity.newBelow");
  await dialog(b, "New");
});

test("editor_window_move_dialog", async () => {
  const b = app.browser;
  await editorOf(b, MACHINE);
  await contextMenu(b, await b.$(`${view(MACHINE)} ${annotation("label")}`));
  await choose(b, "axioms.move");
  await dialog(b, "Move");
});

test("editor_window_quickfix_with_input", async () => {
  const b = app.browser;
  await editorOf(b, QUALITY);
  // The declaration row carries the problems of the entity, a missing comment and a missing label: with a fix for each,
  // Alt+Shift+Enter shows them. „Add Comment…“ asks for the text.
  await b.$(`${view(QUALITY)} [data-focus="d"]`).click();
  await shortcut(b, [Key.Alt, Key.Shift, Key.Enter]);
  await (await byText(b, ".pinned button.fix", "Add Comment")).click();
  await dialog(b, "Add Comment");
});

test("editor_window_quickfix_with_preview", async () => {
  const b = app.browser;
  await editorOf(b, CONTROLS);
  // Alt+Enter pins the popup of the row's problems with their fixes; „Create Inverse“ changes two axioms and shows
  // its preview first.
  await b.$(`${view(CONTROLS)} [data-focus="d"]`).click();
  await shortcut(b, [Key.Alt, Key.Enter]);
  await (await byText(b, "button.fix", "Create Inverse", 5_000)).click();
  await dialog(b, "Create Inverse");
});

test("editor_window_f2_next_problem", async () => {
  const b = app.browser;
  await editorOf(b, MACHINE);
  await (await byText(b, `${view(MACHINE)} *`, MACHINE.iri)).click();
  await shortcut(b, [Key.F2]);
  await byText(b, "button.fix", "Replace with speicherprogrammierbare Steuerung", 5_000);
});

test("a_tab_of_an_editor_window_selects_its_entity_in_the_project_window", async () => {
  const b = app.browser;
  /** Whether the project window is minimized; `minimize` does so first. */
  const minimized = (minimize = false) =>
    b.execute(async (first) => {
      const tauri = (window as unknown as { __TAURI_INTERNALS__: { invoke: (cmd: string, args: object) => Promise<unknown> } }).__TAURI_INTERNALS__;
      if (first) await tauri.invoke("plugin:window|minimize", { label: "main" });
      return tauri.invoke("plugin:window|is_minimized", { label: "main" });
    }, minimize);
  await editorOf(b, CONTROLS);
  await minimized(true);
  await (await byLabel(b, "Tab Actions")).click();
  await choose(b, "entity.selectInEntities");
  // It comes to the front, wherever it was.
  await b.waitUntil(async () => (await minimized()) === false, { timeout: 10_000, timeoutMsg: "the project window stays minimized" });
  await switchTo(b, "main");
  const row = b.$('[role="tree"][aria-label="Entities"] [role="treeitem"][aria-selected="true"]');
  await row.waitForDisplayed({ timeout: 10_000, timeoutMsg: "no selected row in Entities" });
  expect(await textOf(await row.getElement())).toContain(CONTROLS.label);
});
