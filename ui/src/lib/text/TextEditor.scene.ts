// The popup of a problem far to the right in a catalog stays within its editor, also where the jump scrolls to it.

import { afterEach, expect, test } from "vitest";
import { page, userEvent } from "vitest/browser";
import App from "../../App.svelte";
import type { Diagnostic } from "../api/bindings";
import { foreign, t } from "../i18n/i18n.svelte";
import { clearAnswers } from "../popup/answers";
import { coreMock, LOOKS, mockApp, mounted, settled, until } from "../scene";

afterEach(() => page.viewport(1280, 800));

const NAME = "http://www.ontologydesignpatterns.org/ont/dul/DUL.owl";
const LINE = `  <uri id="Imports Wizard Entry" name="${NAME}" uri="imports/${"a-folder-with-a-name/".repeat(3)}DUL.owl"/>`;
const TEXT = `<?xml version="1.0" encoding="UTF-8" standalone="no"?>\n<catalog prefer="public" xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">\n${LINE}\n</catalog>\n`;
const WRONG = "DUL.owl";
const from = TEXT.lastIndexOf(WRONG);

const problem: Diagnostic = {
  id: "far",
  rule: "project.catalog-iri-mismatch",
  severity: "Error",
  locations: [],
  message: foreign("The file has another ontology IRI than the entry says"),
  detail: null,
  related: [],
  suppressible: true,
  fixes: [],
};
const box = (selector: string) => document.querySelector(selector)!.getBoundingClientRect();
/** The popup lies in the content of the editor, reads without scrolling sideways and leaves the marked text free. */
function stands() {
  const popup = box(".gpop");
  const area = document.querySelector(".cm-editor")!.closest("[data-popup-bounds]")!.getBoundingClientRect();
  expect(popup.left, "left").toBeGreaterThanOrEqual(area.left);
  expect(popup.right, "right").toBeLessThanOrEqual(area.right);
  expect(popup.top, "top").toBeGreaterThanOrEqual(area.top);
  expect(popup.bottom, "bottom").toBeLessThanOrEqual(area.bottom);
  const inner = document.querySelector<HTMLElement>(".gpop-s")!;
  expect(inner.scrollWidth, "as wide as its content").toBeLessThanOrEqual(inner.clientWidth);
  const mark = box(".cm-content [data-problems]");
  expect(popup.top >= mark.bottom || popup.bottom <= mark.top, "the text stays free").toBe(true);
}

for (const [width, height] of [
  [1280, 800],
  [900, 600],
  [640, 420],
]) {
  test(`the_popup_of_a_problem_far_right_in_a_catalog_stays_in_the_editor_at_${width}`, async () => {
    await page.viewport(width, height);
    mockApp(LOOKS[0], (cmd, args) => {
      if (cmd === "read_file") return { path: args.path, text: TEXT, hash: "saved" };
      if (cmd === "text_problems") return { revision: 4, partial: false, hash: "saved", problems: [{ id: problem.id, rule: problem.rule, severity: problem.severity, line: 3, range: { from, to: from + WRONG.length } }] };
      if (cmd === "diagnostics_by_id") return [problem];
      return coreMock(cmd, args);
    });
    await mounted(App, {}, async () => {
      const files = () => [...document.querySelectorAll<HTMLElement>(`[role="tree"][aria-label="${t("tool-project")}"] [role="treeitem"]`)];
      await until(() => files().some((row) => row.textContent?.includes("catalog-v001.xml")), "the file tree");
      await userEvent.dblClick(files().find((row) => row.textContent?.includes("catalog-v001.xml"))!);
      await until(() => document.querySelector(".cm-content [data-problems]") !== null, "the marked text");
      await settled();
      document.querySelector<HTMLElement>(".cm-content")!.focus();
      await userEvent.keyboard("{F2}");
      await until(() => document.querySelector(".gpop .pa") !== null, "the popup");
      await settled();
      stands();
    });
    clearAnswers();
  });
}
