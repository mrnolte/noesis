// The app in German: entities show their German labels, and a search finds them by what does not show.

import { afterAll, beforeAll, expect, test } from "vitest";
import { type App, startApp } from "../support/app";
import { treeRow } from "../support/project";
import { switchTo, textOf } from "../support/ui";
import { say } from "../support/words";

let app: App;
beforeAll(async () => {
  app = await startApp({ project: "acme-mfg", language: "de" });
});
afterAll(async () => {
  await app?.close();
});

test("a_problem_found_by_the_short_form_of_an_entity_shows_it_beside_the_german_name", async () => {
  const b = app.browser;
  await switchTo(b, "main");
  const row = await treeRow(b, say("menu-problems"), "controls", "steuert");
  const found = row.$(`[title="${say("found-by")}"]`);
  await found.waitForDisplayed({ timeout: 10_000, timeoutMsg: "no sign of what the row was found by" });
  expect(await textOf(await found.getElement())).toMatch(/^(\w*:)?controls$/);
  expect(await textOf(await found.$("mark").getElement())).toBe("controls");
  const [grey, words] = await b.execute((by) => [by, by.parentElement!].map((element) => getComputedStyle(element).color), await found.getElement());
  expect(grey, "grey beside the words").not.toBe(words);
});
