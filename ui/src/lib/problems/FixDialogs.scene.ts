// The dialogs of a quick fix: the preview with removed and added rows, other
// changes and the files; the input of a text; the input of a file path with „Browse…“; in both themes.

import { createRawSnippet, tick } from "svelte";
import { expect, test } from "vitest";
import { page } from "vitest/browser";
import type { QuickFixPreview, TokenDto } from "../api/bindings";
import { foreign } from "../i18n/i18n.svelte";
import { entity } from "../fixtures";
import { Workspace } from "../shell/workspace.svelte";
import ViewHost from "../shell/ViewHost.svelte";
import { coreMock, MFG, mockApp, mounted, projectInfo, setTheme, settled, shoot, THEMES } from "../scene";

const space: TokenDto = { type: "Space", text: " " };
const keyword = (text: string): TokenDto[] => [space, { type: "Keyword", text }, space];
const preview: QuickFixPreview = {
  files: ["/p/acme-mfg/ontologies/mfg.ttl", "/p/acme-mfg/ontologies/mfg-de.ttl"],
  key: "k",
  label: foreign("Create Inverse"),
  added: [
    [entity("controlledBy", `${MFG}controlledBy`), ...keyword("Type"), { type: "Keyword", text: "ObjectProperty" }],
    [entity("controls", `${MFG}controls`), ...keyword("InverseOf"), entity("controlledBy", `${MFG}controlledBy`)],
  ],
  removed: [[entity("controls", `${MFG}controls`), ...keyword("Range"), entity("Machine", `${MFG}Machine`)]],
  other: [foreign("Prefix prov: removed")],
  confirm: true,
};

test("a_save_question_parks_the_rename_dialog_until_it_is_dismissed", async () => {
  mockApp("dark", coreMock);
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
  mockApp("dark", coreMock);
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

for (const theme of THEMES) {
  test(`scene_fix_dialogs_${theme}`, async () => {
    setTheme(theme);
    mockApp(theme, coreMock);
    const ws = new Workspace();
    ws.project = projectInfo();
    ws.current = 3;
    ws.dialog.replace({ type: "quickfixPreview", value: { type: "preview", title: foreign("Create Inverse"), preview, changed: false, resolve: () => {} } });
    await mounted(ViewHost, { ws, children: createRawSnippet(() => ({ render: () => "<main></main>" })) }, async () => {
      await settled();
      await shoot(page.getByRole("dialog"), `fix-preview-${theme}`);
      ws.dialog.replace({ type: "quickfixInput", value: { type: "input", title: foreign("Add Comment…"), prompt: foreign("Comment"), kind: "Text", initial: "", resolve: async () => {} } });
      await tick();
      await settled();
      await shoot(page.getByRole("dialog"), `fix-input-${theme}`);
      ws.dialog.replace({ type: "quickfixInput", value: { type: "input", title: foreign("Map to Local File…"), prompt: foreign("File"), kind: "FilePath", initial: "imports/acme-qa-1.4.0.owl", resolve: async () => {} } });
      await tick();
      await settled();
      await shoot(page.getByRole("dialog"), `fix-input-file-${theme}`);
    });
    ws.stop();
  });
}
