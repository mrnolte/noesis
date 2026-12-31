// The dialogs of a quick fix: the preview with removed and added rows, other
// changes and the files, the same with warnings; a removed statement with its annotations, which are lost; the input of a text; the input of a file path with „Browse…“; in both themes and languages.

import { createRawSnippet, tick } from "svelte";
import { expect, test } from "vitest";
import { page } from "vitest/browser";
import type { QuickFixPreview, TokenDto } from "../api/bindings";
import { foreign, msg } from "../i18n/i18n.svelte";
import { entity } from "../fixtures";
import { Workspace } from "../shell/workspace.svelte";
import ViewHost from "../shell/ViewHost.svelte";
import { coreMock, LOOKS, made, MFG, mockApp, mounted, projectInfo, settled, shoot } from "../scene";

const space: TokenDto = { type: "Space", text: " " };
const keyword = (text: string): TokenDto[] => [space, { type: "Keyword", text }, space];
const preview = (): QuickFixPreview => ({
  files: ["/p/acme-mfg/ontologies/mfg.ttl", "/p/acme-mfg/ontologies/mfg-de.ttl"],
  key: "k",
  label: foreign(made("Create Inverse", "Inverse anlegen")),
  added: [
    { tokens: [entity("controlledBy", `${MFG}controlledBy`), ...keyword("Type"), { type: "Keyword", text: "ObjectProperty" }], depth: 0 },
    { tokens: [entity("controls", `${MFG}controls`), ...keyword("InverseOf"), entity("controlledBy", `${MFG}controlledBy`)], depth: 0 },
  ],
  removed: [{ tokens: [entity("controls", `${MFG}controls`), ...keyword("Range"), entity("Machine", `${MFG}Machine`)], depth: 0 }],
  other: [foreign(made("Prefix prov: removed", "Präfix prov: entfernt"))],
  warnings: [],
  confirm: true,
});
/** What the check of a new entity warns of: its IRI is taken, and its creator is unknown. */
const WARNINGS = [
  msg("check-entity-numbered", { entity: { type: "Text", value: "controlledBy" }, file: { type: "Text", value: "mfg.ttl" }, new: { type: "Text", value: "controlledBy2" } }),
  msg("check-no-creator"),
];

/** An annotation as a row shows it. */
const annotation = (property: string, value: string): TokenDto[] => [
  { type: "Entity", kind: "AnnotationProperty", iri: `http://example.org/${property}`, text: property },
  space,
  { type: "Literal", value, lang: "en", datatype: null, text: `"${value}"@en` },
];
/** A duplicate that goes with its source, which the other statement does not have. */
const duplicate = (): QuickFixPreview => ({
  ...preview(),
  files: ["/p/acme-mfg/tools/terms.ttl"],
  added: [],
  removed: [
    { tokens: [entity("Mill", `${MFG}Mill`), space, ...annotation("rdfs:comment", "Cuts metal with a rotating tool")], depth: 0 },
    { tokens: annotation("dc:source", "Handbook"), depth: 1 },
    { tokens: annotation("rdfs:comment", "Page 12"), depth: 2 },
  ],
  other: [],
  warnings: [msg("fix-loses-annotations", { count: { type: "Number", value: 2 }, annotations: { type: "List", value: [{ type: "Text", value: 'dc:source "Handbook"@en' }, { type: "Text", value: 'rdfs:comment "Page 12"@en' }] } })],
});

test("a_save_question_parks_the_rename_dialog_until_it_is_dismissed", async () => {
  mockApp(LOOKS[0], coreMock);
  const ws = new Workspace();
  ws.project = projectInfo();
  ws.dialog.replace({ type: "renameProject" });
  await mounted(ViewHost, { ws, children: createRawSnippet(() => ({ render: () => "<main></main>" })) }, async () => {
    const rename = document.querySelector<HTMLElement>('[aria-label="Rename Project"]')!;
    expect(getComputedStyle(rename).visibility).toBe("visible");
    ws.saving.show({ type: "rewrite", docs: [3] });
    await tick();
    expect(getComputedStyle(rename).visibility).toBe("hidden");
    expect(document.querySelector('.dlg[aria-label^="Save"]')?.hasAttribute("inert")).toBe(false);
    ws.saving.dismiss();
    await tick();
    expect(getComputedStyle(rename).visibility).toBe("visible");
  });
  ws.stop();
});

test("simultaneous_dialogs_leave_only_the_top_one_interactive", async () => {
  mockApp(LOOKS[0], coreMock);
  const ws = new Workspace();
  ws.project = projectInfo();
  await mounted(ViewHost, { ws, children: createRawSnippet(() => ({ render: () => "<main></main>" })) }, async () => {
    ws.dialog.replace({ type: "renameProject" });
    ws.saving.show({ type: "rewrite", docs: [3] });
    await tick();
    const frames = Array.from(document.querySelectorAll<HTMLElement>(".dlg"));
    const visible = () => frames.filter((frame) => frame.isConnected && getComputedStyle(frame).visibility === "visible");
    expect(visible()).toHaveLength(1);
    expect(visible()[0].contains(document.activeElement)).toBe(true);
    if (visible()[0].getAttribute("aria-label") === "Rename Project") {
      const rename = ws.dialog.current;
      if (rename) ws.dialog.close(rename);
    } else {
      ws.saving.dismiss();
    }
    await tick();
    expect(visible()).toHaveLength(1);
    await Promise.resolve();
    expect(visible()[0].contains(document.activeElement)).toBe(true);
  });
  ws.stop();
});

for (const look of LOOKS) {
  test(`scene_fix_dialogs_${look.name}`, async () => {
    mockApp(look, coreMock);
    const ws = new Workspace();
    ws.project = projectInfo();
    ws.current = 3;
    ws.dialog.replace({ type: "quickfixPreview", value: { type: "preview", title: foreign(made("Create Inverse", "Inverse anlegen")), preview: preview(), changed: false, resolve: () => {} } });
    await mounted(ViewHost, { ws, children: createRawSnippet(() => ({ render: () => "<main></main>" })) }, async () => {
      await settled();
      await shoot(page.getByRole("dialog"), `fix-preview-${look.name}`);
      ws.dialog.replace({ type: "quickfixPreview", value: { type: "preview", title: foreign(made("Create Inverse", "Inverse anlegen")), preview: { ...preview(), warnings: WARNINGS }, changed: false, resolve: () => {} } });
      await tick();
      await settled();
      await shoot(page.getByRole("dialog"), `fix-preview-warned-${look.name}`);
      ws.dialog.replace({ type: "quickfixInput", value: { type: "input", title: msg("fix-add-comment"), prompt: msg("prompt-comment"), kind: "Text", initial: "", resolve: async () => {} } });
      await tick();
      await settled();
      await shoot(page.getByRole("dialog"), `fix-input-${look.name}`);
      ws.dialog.replace({ type: "quickfixInput", value: { type: "input", title: msg("fix-map-to-local-file"), prompt: foreign(made("File", "Datei")), kind: "FilePath", initial: "imports/acme-qa-1.4.0.owl", resolve: async () => {} } });
      await tick();
      await settled();
      await shoot(page.getByRole("dialog"), `fix-input-file-${look.name}`);
    });
    ws.stop();
  });
}

for (const look of LOOKS) {
  test(`scene_fix_loses_annotations_${look.name}`, async () => {
    mockApp(look, coreMock);
    const ws = new Workspace();
    ws.project = projectInfo();
    ws.current = 3;
    const title = msg("fix-remove-duplicate-in", { file: { type: "Text", value: "tools/terms.ttl" } });
    ws.dialog.replace({ type: "quickfixPreview", value: { type: "preview", title, preview: duplicate(), changed: false, resolve: () => {} } });
    await mounted(ViewHost, { ws, children: createRawSnippet(() => ({ render: () => "<main></main>" })) }, async () => {
      await settled();
      // Each annotation stands to the right of what it is on.
      const lefts = [...document.querySelectorAll(".dlg .tokens")].map((tokens) => tokens.getBoundingClientRect().left);
      expect(lefts).toEqual([...new Set(lefts)].sort((a, b) => a - b));
      expect(lefts).toHaveLength(3);
      await shoot(page.getByRole("dialog"), `fix-loses-annotations-${look.name}`);
    });
    ws.stop();
  });
}
