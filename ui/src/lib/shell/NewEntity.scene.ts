// The dialog: „New Subclass“ with its field, kind and ontology, as every dialog is
// built (`Dialog.svelte`); with a number, creator and date; and with no number left. In both themes and languages.

import { test } from "vitest";
import type { NewEntityPreview, TokenDto } from "../api/bindings";
import { msg } from "../i18n/i18n.svelte";
import { page } from "vitest/browser";
import NewEntity from "./NewEntity.svelte";
import { Workspace } from "./workspace.svelte";
import { coreMock, LOOKS, MFG, mockApp, mounted, projectInfo, settled, shoot, until } from "../scene";

for (const look of LOOKS) {
  test(`scene_new_entity_dialog_${look.name}`, async () => {
    mockApp(look, coreMock);
    const ws = new Workspace();
    ws.project = projectInfo();
    ws.current = 3;
    const context = { type: "below" as const, kind: "Class" as const, parent: `${MFG}Machine`, name: "Machine" };
    await mounted(NewEntity, { ws, context, onclose: () => {} }, async () => {
      await settled();
      await shoot(page.getByRole("dialog"), `new-entity-dialog-${look.name}`);
    });
    ws.stop();
  });

  for (const full of [false, true]) {
    const name = full ? "new-entity-range-full" : "new-entity-numbered";
    test(`scene_${name.replaceAll("-", "_")}_${look.name}`, async () => {
      const iri = `${MFG}ACME_0002000`;
      const entity: TokenDto = { type: "Entity", text: "ACME_0002000", iri, kind: "Class" };
      const says = (property: string, value: TokenDto): TokenDto[] => [entity, { type: "Space", text: " " }, { type: "Entity", text: property, iri: property, kind: "AnnotationProperty" }, { type: "Space", text: " " }, value];
      const [me, now] = ["https://orcid.org/0000-0002-1825-0097", "2026-01-02T03:04:05Z"];
      const preview: NewEntityPreview = {
        revision: 1,
        doc: 3,
        generated: full ? null : iri,
        generated_shown: full ? null : ":ACME_0002000",
        iri: full ? null : iri,
        created: now,
        axioms: full ? [] : [
          [{ type: "Keyword", text: "Class" }, { type: "Space", text: " " }, entity],
          says("rdfs:label", { type: "Literal", value: "Cutting Tool", lang: "en", datatype: null, text: '"Cutting Tool"@en' }),
          says("dcterms:creator", { type: "Iri", iri: me, text: me }),
          says("dcterms:created", { type: "Literal", value: now, lang: null, datatype: "http://www.w3.org/2001/XMLSchema#dateTime", text: `"${now}"^^xsd:dateTime` }),
        ],
        checks: full ? [{ code: "Settings", blocker: true, message: msg("check-range-full", { range: "2000-2999" }) }, { code: "Settings", blocker: false, message: msg("check-no-creator") }] : [],
        key: "",
      };
      mockApp(look, (cmd, args) => (cmd === "preview_new_entity" ? preview : coreMock(cmd, args)));
      const ws = new Workspace();
      ws.project = projectInfo();
      ws.current = 3;
      await mounted(NewEntity, { ws, context: { type: "any" as const, kind: "Class" as const }, onclose: () => {} }, async () => {
        await page.getByRole("textbox").first().fill("cutting tool");
        await until(() => document.querySelector(full ? ".ne .note.error" : ".ne .fold") !== null, "the preview");
        const fold = document.querySelector<HTMLElement>('.ne .fold[aria-expanded="false"]');
        fold?.click();
        await settled();
        await shoot(page.getByRole("dialog"), `${name}-${look.name}`);
      });
      ws.stop();
    });
  }
}
