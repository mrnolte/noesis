// The dialog: „New Subclass“ with its field, kind and ontology, as every dialog is
// built (`Dialog.svelte`), in both themes.

import { test } from "vitest";
import { page } from "vitest/browser";
import NewEntity from "./NewEntity.svelte";
import { Workspace } from "./workspace.svelte";
import { coreMock, MFG, mockApp, mounted, projectInfo, setTheme, settled, shoot, THEMES } from "../scene";

for (const theme of THEMES) {
  test(`scene_new_entity_dialog_${theme}`, async () => {
    setTheme(theme);
    mockApp(theme, coreMock);
    const ws = new Workspace();
    ws.project = projectInfo();
    ws.current = 3;
    const context = { type: "below" as const, kind: "Class" as const, parent: `${MFG}Machine`, name: "Machine" };
    await mounted(NewEntity, { ws, context, onclose: () => {} }, async () => {
      await settled();
      await shoot(page.getByRole("dialog"), `new-entity-dialog-${theme}`);
    });
    ws.stop();
  });
}
