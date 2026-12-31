// The problem part of the context popup: pinned by F2 („Problem 2 of 7“), four
// problems of every severity with their fixes, one more than it shows at once („+1 More“); one in its popup, whose fix
// warns of something beside it; in both themes and languages.

import { expect, onTestFinished, test } from "vitest";
import { page, userEvent } from "vitest/browser";
import type { Arg, Diagnostic, Message, QuickFix, QuickFixPreview } from "../api/bindings";
import { entity as token } from "../fixtures";
import { msg, oneOf, t } from "../i18n/i18n.svelte";
import ContextPopup from "../popup/ContextPopup.svelte";
import { Hover } from "../popup/hover.svelte";
import { Workspace } from "../shell/workspace.svelte";
import ProblemArea from "./ProblemArea.svelte";
import { coreMock, LOOKS, MFG, mockApp, mounted, projectInfo, settled, shoot } from "../scene";

const entity = (value: string): Arg => ({ type: "Entity", value });
const location = { file: "/p/acme-mfg/ontologies/mfg.ttl", line: 27, column: 5, range: null, doc: 3, axiom: null, anchor: null, view: null };

function diagnostic(id: string, rule: string, severity: Diagnostic["severity"], message: Message, fixes: Omit<QuickFix, "key" | "name">[]): Diagnostic {
  return { id, rule, severity, locations: [location], message, detail: null, related: id === "d1" ? [{ ...location, line: 12 }] : [], fixes: fixes.map((fix, i) => ({ ...fix, key: `${id}-${i}`, name: `${id}-${i}` })), suppressible: true };
}

const DIAGNOSTICS: Diagnostic[] = [
  diagnostic("d1", "import.unresolved", "Error", msg("problem-import-unresolved", { import: entity("https://w3id.org/acme/qa/1.4.0") }), [
    { title: msg("fix-map-to-local-file"), kind: { type: "Input", input: "FilePath", initial: "", prompt: msg("prompt-local-file") } },
    { title: msg("fix-remove-import"), kind: { type: "Change", components: 1 } },
  ]),
  diagnostic("d2", "literal.no-language", "Warning", msg("problem-no-language", { property: "comment" }), [
    { title: msg("fix-tag-as", { language: "en" }), kind: { type: "Change", components: 1 } },
    { title: msg("fix-tag-as", { language: "de" }), kind: { type: "Change", components: 1 } },
  ]),
  diagnostic("d3", "prefix.unused", "WeakWarning", msg("problem-prefix-unused", { prefix: { type: "Code", value: "prov:" } }), [
    { title: msg("fix-remove-prefix", { prefix: { type: "Code", value: "prov:" } }), kind: { type: "Change", components: 1 } },
  ]),
  diagnostic("d4", "annotation.missing-comment", "Info", msg("problem-missing-comment", { kind: oneOf("Class"), entity: entity(`${MFG}Machine`) }), [
    { title: msg("fix-add-comment"), kind: { type: "Input", input: "Text", initial: "", prompt: msg("prompt-comment") } },
  ]),
];

for (const look of LOOKS) {
  test(`scene_problem_area_${look.name}`, async () => {
    mockApp(look, (cmd, args) => (cmd === "diagnostics_by_id" ? DIAGNOSTICS.filter((d) => (args.ids as string[]).includes(d.id)) : coreMock(cmd, args)));
    const ws = new Workspace();
    ws.project = projectInfo();
    ws.current = 3;
    const props = { ws, ids: DIAGNOSTICS.map((d) => d.id), revision: 4, pinned: true, position: { n: 2, of: 7 }, onclose: () => {} };
    await mounted(ProblemArea, props, async () => {
      // As wide as the context popup it sits in.
      (document.getElementById("app") as HTMLElement).style.width = "440px";
      // The fourth problem waits behind „+1 More“; the first three show with their fixes.
      await expect.element(page.getByText("prov:").last()).toBeVisible();
      await settled();
      await shoot(page.getByRole("group", { name: t("menu-problems") }), `problem-area-${look.name}`);
    });
    ws.stop();
  });
}

// Beside the popup stands what the chosen fix changes and what it warns of.
const INVERSE = diagnostic("d5", "modeling.missing-inverse", "WeakWarning", msg("problem-missing-inverse", { kind: oneOf("ObjectProperty"), entity: entity(`${MFG}controls`) }), [
  { title: msg("fix-create-inverse", { entity: { type: "Code", value: "controlledBy" } }), kind: { type: "Change", components: 1 } },
]);
const PREVIEW: QuickFixPreview = {
  files: [location.file],
  key: "k",
  label: INVERSE.fixes[0].title,
  added: [{ tokens: [token("controls", `${MFG}controls`), { type: "Space", text: " " }, { type: "Keyword", text: "InverseOf" }, { type: "Space", text: " " }, token("controlledBy2", `${MFG}controlledBy2`)], depth: 0 }],
  removed: [],
  other: [],
  warnings: [
    msg("check-entity-numbered", { entity: { type: "Text", value: "controlledBy" }, file: { type: "Text", value: "mfg.ttl" }, new: { type: "Text", value: "controlledBy2" } }),
    msg("check-no-creator"),
  ],
  confirm: true,
};

for (const look of LOOKS) {
  test(`scene_problem_area_warned_${look.name}`, async () => {
    await page.viewport(1000, 260);
    onTestFinished(() => page.viewport(1280, 800));
    mockApp(look, (cmd, args) => (cmd === "diagnostics_by_id" ? [INVERSE] : cmd === "preview_quick_fix" ? PREVIEW : coreMock(cmd, args)));
    const ws = new Workspace();
    ws.project = projectInfo();
    ws.current = 3;
    const hover = new Hover(() => undefined);
    const detach = hover.attach(document);
    onTestFinished(() => {
      detach();
      ws.stop();
    });
    await mounted(ContextPopup, { hover, revision: 4, tagClass: (doc: number) => ws.tagClass(doc), ws }, async () => {
      const anchor = document.createElement("span");
      anchor.textContent = "controls";
      anchor.style.cssText = "position:absolute;left:12px;top:12px";
      document.body.append(anchor);
      // Asked for with a key: the first fix shows what it does.
      await userEvent.keyboard("{Alt}");
      hover.pin(anchor, { type: "problem", problems: [INVERSE.id] });
      await expect.element(page.getByText(t("check-no-creator"))).toBeVisible();
      await settled();
      await shoot(page, `problem-area-warned-${look.name}`);
    });
  });
}
