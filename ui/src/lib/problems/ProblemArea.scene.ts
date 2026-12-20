// The problem part of the context popup: pinned by F2 („Problem 2 of 7“), four
// problems of every severity with their fixes, one more than it shows at once („+1 More“), in both themes.

import { expect, test } from "vitest";
import { page } from "vitest/browser";
import type { Diagnostic, QuickFix, Segment } from "../api/bindings";
import { Workspace } from "../shell/workspace.svelte";
import ProblemArea from "./ProblemArea.svelte";
import { coreMock, MFG, mockApp, mounted, projectInfo, setTheme, settled, shoot, THEMES } from "../scene";

const text = (value: string): Segment => ({ type: "Text", value });
const entity = (value: string): Segment => ({ type: "Entity", value });
const location = { file: "/p/acme-mfg/ontologies/mfg.ttl", line: 27, column: 5, range: null, doc: 3, axiom: null, anchor: null, view: null };

function diagnostic(id: string, rule: string, severity: Diagnostic["severity"], message: Segment[], fixes: Omit<QuickFix, "key">[]): Diagnostic {
  return { id, rule, severity, locations: [location], message, detail: [], related: [], fixes: fixes.map((fix, i) => ({ ...fix, key: `${id}-${i}` })), suppressible: true };
}

const DIAGNOSTICS: Diagnostic[] = [
  diagnostic("d1", "import.unresolved", "Error", [text("Import "), entity("https://w3id.org/acme/qa/1.4.0"), text(" cannot be resolved")], [
    { title: [text("Map to Local File…")], kind: { type: "Input", input: "FilePath", initial: "", prompt: "File" } },
    { title: [text("Remove Import")], kind: { type: "Change", components: 1 } },
  ]),
  diagnostic("d2", "literal.no-language", "Warning", [text("Text without language tag in comment")], [
    { title: [text("Tag as @en")], kind: { type: "Change", components: 1 } },
    { title: [text("Tag as @de")], kind: { type: "Change", components: 1 } },
  ]),
  diagnostic("d3", "prefix.unused", "WeakWarning", [text("Prefix "), { type: "Code", value: "prov:" }, text(" is declared but never used")], [
    { title: [text("Remove Prefix")], kind: { type: "Change", components: 1 } },
  ]),
  diagnostic("d4", "annotation.missing-comment", "Info", [entity(`${MFG}Machine`), text(" has no comment")], [
    { title: [text("Add Comment…")], kind: { type: "Input", input: "Text", initial: "", prompt: "Comment" } },
  ]),
];

for (const theme of THEMES) {
  test(`scene_problem_area_${theme}`, async () => {
    setTheme(theme);
    mockApp(theme, (cmd, args) => (cmd === "diagnostics_by_id" ? DIAGNOSTICS.filter((d) => (args.ids as string[]).includes(d.id)) : coreMock(cmd, args)));
    const ws = new Workspace();
    ws.project = projectInfo();
    ws.current = 3;
    const props = { ws, ids: DIAGNOSTICS.map((d) => d.id), revision: 4, pinned: true, position: { n: 2, of: 7 }, onclose: () => {} };
    await mounted(ProblemArea, props, async () => {
      // As wide as the context popup it sits in.
      (document.getElementById("app") as HTMLElement).style.width = "440px";
      // The fourth problem waits behind „+1 More“; the first three show with their fixes.
      await expect.element(page.getByText("Remove Prefix")).toBeVisible();
      await settled();
      await shoot(page.getByRole("group", { name: "Problems" }), `problem-area-${theme}`);
    });
    ws.stop();
  });
}
