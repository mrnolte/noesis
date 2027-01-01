// The focus mode: what floats over the top right of its content stays beside the bar of its tools.

import { expect, test } from "vitest";
import { shownAt } from "../fixtures";
import { coreMock, LOOKS, MFG, mockApp, mounted, projectInfo, settled, until } from "../scene";
import EditorArea from "./EditorArea.svelte";
import { Workspace } from "./workspace.svelte";

const DOC = { id: 3, name: "mfg", path: shownAt("/p/acme-mfg/ontologies/mfg.ttl"), editable: true, dirty: false, gone: false };

test("the_tools_of_the_focus_mode_stay_free_of_what_floats_over_its_content", async () => {
  mockApp(LOOKS[0], (cmd, args) => {
    if (cmd === "open_source") return { editor: 1, view: { version: 4, partial: false, doc: DOC, format: "Turtle", language: "turtle", text: "# text", editable: true, reason: null } };
    if (cmd === "source_decorations") return { version: 4, doc: 3, highlights: [], folds: [], broken: [], problems: [], provisional: false };
    if (cmd === "problem_groups") return { revision: 4, stand: 1, partial: false, groups: [{ key: { type: "Severity", severity: "Error" }, ids: ["d1"] }] };
    return coreMock(cmd, args);
  });
  const ws = new Workspace();
  ws.project = projectInfo();
  ws.current = 3;
  ws.openTab({ type: "ontology", doc: 3 });
  await mounted(EditorArea, { ws }, async () => {
    document.getElementById("app")!.style.cssText = "display: flex; width: 860px; height: 300px";
    ws.enterFocus();
    const box = (selector: string) => document.querySelector(selector)!.getBoundingClientRect();
    /** What floats is `selector`: wholly left of the bar, close to it. */
    const beside = async (selector: string, when: string) => {
      await until(() => document.querySelector(selector) !== null, selector);
      await settled();
      const gap = box(".fbar").left - box(selector).right;
      expect(gap, `${selector}, ${when}`).toBeGreaterThan(0);
      expect(gap, `${selector}, ${when}`).toBeLessThan(30);
    };
    const buttons = () => document.querySelectorAll(".fbar > button").length;
    await beside(".vtools", "without a history");
    const plain = buttons();
    ws.select({ type: "entity", iri: `${MFG}Machine` }, "Machine", "Class");
    ws.select({ type: "ontology", doc: 3 }, "mfg", "Ontology");
    await beside(".vtools", "with a way back");
    ws.select({ type: "entity", iri: `${MFG}Machine` }, "Machine", "Class");
    ws.focusGoBack();
    await beside(".vtools", "with both ways");
    expect(buttons()).toBe(plain + 2);
    ws.setMode(ws.focusTab!, "source");
    await beside(".src .over", "with both ways");
  });
  ws.stop();
});
