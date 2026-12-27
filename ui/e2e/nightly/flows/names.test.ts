// What a screen reader says at each stop of Tab, as the web view works it out for the system: a name and a role
// everywhere, and in the dialog for a new entity the right ones.

import { afterAll, beforeAll, expect, test } from "vitest";
import { type App, startApp } from "../../support/app";
import { leaveFocusMode, openEntity } from "../../support/project";
import { checked, idle, Key, mainMenu, shortcut, switchTo } from "../../support/ui";

let app: App;
beforeAll(async () => {
  app = await startApp({ project: "acme-mfg" });
  await switchTo(app.browser, "main");
});
afterAll(async () => {
  await app?.close();
});

type Browser = WebdriverIO.Browser;

/** The role and the name of every stop of Tab, from the one that has the focus until it comes round. */
async function stops(b: Browser): Promise<string[]> {
  const all: string[] = [];
  for (let i = 0; i < 150; i++) {
    const round = await b.execute(() => {
      const at = document.activeElement;
      if (at === null || at === document.body) return "none";
      if (at.hasAttribute("data-stop")) return "seen";
      at.setAttribute("data-stop", "");
      return "new";
    });
    if (round === "seen") return all;
    if (round === "new") {
      const element = await b.$(await b.getActiveElement()).getElement();
      const role = await element.getComputedRole();
      // The driver of WebKitGTK calls a tree generic, and gives no name to a row that has it from its words.
      const known = role === "generic" ? ((await element.getAttribute("role")) ?? role) : role;
      let name = await element.getComputedLabel();
      if (name === "" && known === "treeitem" && process.platform === "linux") name = await element.getText();
      all.push(`${known}: ${name}`);
    }
    await shortcut(b, [Key.Tab]);
  }
  throw new Error(`Tab does not come round: ${all.join(", ")}`);
}

const nameless = (all: string[]) => all.filter((stop) => /^(|generic|none|presentation): |: \s*$/.test(stop));

test("every_stop_of_tab_in_the_project_window_has_a_name_and_a_role", async () => {
  const b = app.browser;
  await openEntity(b, "Classes", "Machine", "Maschine");
  await leaveFocusMode(b);
  await idle(b);
  await checked(b);
  const all = await stops(b);
  expect(nameless(all)).toEqual([]);
  for (const stop of ["button: Main Menu", "button: Tab Actions", "textbox: Filter Classes", "button: Next Problem", "button: Hide Problems"]) expect(all).toContain(stop);
});

test("the_dialog_for_a_new_entity_says_what_each_part_is", async () => {
  const b = app.browser;
  await mainMenu(b, "File", "file.new", "file.newEntity");
  await b.$('[role="dialog"]').waitForDisplayed({ timeout: 10_000 });
  // The driver of WebKitGTK passes over `aria-labelledby`.
  const target = process.platform === "win32" ? "Target Ontology mfg-de (Current Ontology)" : "Target Ontology";
  expect(await stops(b)).toEqual([
    "textbox: Name",
    "checkbox: Generate IRI",
    `button: ${target}`,
    "button: Cancel",
    "button: Close",
    ...["Class", "Object Property", "Data Property", "Annotation Property", "Individual", "Datatype"].map((kind) => `radio: ${kind}`),
  ]);
});
