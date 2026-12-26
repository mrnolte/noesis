// The chooser of the ontologies a filter shows, one of them chosen, in both themes and languages.

import { test } from "vitest";
import { page } from "vitest/browser";
import { t } from "../i18n/i18n.svelte";
import { coreMock, LOOKS, mockApp, mounted, projectInfo, settled, shoot, until } from "../scene";
import OntologyChooser from "./OntologyChooser.svelte";
import { Workspace } from "./workspace.svelte";

for (const look of LOOKS) {
  test(`scene_ontology_chooser_${look.name}`, async () => {
    mockApp(look, coreMock);
    const ws = new Workspace();
    ws.project = projectInfo();
    const chooser = { title: t("tree-choose-declared"), get: () => ({ mode: "Chosen" as const, chosen: [3] }), set: () => {}, x: 40, y: 40, menu: null };
    await mounted(OntologyChooser, { ws, chooser, onclose: () => {} }, async () => {
      await until(() => document.querySelectorAll('[aria-checked]').length === 2, "the ontologies");
      await settled();
      await shoot(page.getByRole("group"), `ontology-chooser-${look.name}`);
    });
    ws.stop();
  });
}
