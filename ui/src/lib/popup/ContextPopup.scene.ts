// The context popup of a reference: a deprecated entity of an import with its annotations, axioms with names of every
// kind, and two problems at the reference; in both themes and languages.

import { onTestFinished, test } from "vitest";
import { page } from "vitest/browser";
import type { Diagnostic, DocRef, EntityKindDto, ReferenceView, TokenDto } from "../api/bindings";
import { shownAt } from "../fixtures";
import { made, coreMock, LOOKS, MFG, mockApp, mounted, projectInfo, settled, shoot, until } from "../scene";
import { msg } from "../i18n/i18n.svelte";
import { Workspace } from "../shell/workspace.svelte";
import { clearAnswers } from "./answers";
import ContextPopup from "./ContextPopup.svelte";
import { Hover } from "./hover.svelte";

const IRI = `${MFG}Machine`;
const BFO: DocRef = { id: 0, name: "bfo-2020", path: shownAt("/p/acme-mfg/imports/bfo-2020.owl"), editable: false, dirty: false, gone: false };

const space: TokenDto = { type: "Space", text: " " };
const word = (text: string): TokenDto => ({ type: "Keyword", text });
const punct = (text: string): TokenDto => ({ type: "Punct", text });
const name = (kind: EntityKindDto, text: string): TokenDto => ({ type: "Entity", kind, iri: `${MFG}${text}`, text });

const view = (): ReferenceView => ({
  revision: 4,
  partial: false,
  iri: IRI,
  name: "Machine",
  shown: { text: "Machine", source: msg("name-from-fragment"), ambiguous: null },
  kinds: ["Class"],
  declared_in: BFO,
  editable: false,
  imported_from: { doc: BFO, title: "BFO 2020" },
  deprecated: true,
  annotations: [
    {
      id: { doc: 0, key: 1 },
      editable: false,
      cell: {
        property: { type: "Entity", kind: "AnnotationProperty", iri: "http://www.w3.org/2000/01/rdf-schema#comment", text: "rdfs:comment" },
        value: {
          text: "",
          value_type: { type: "Language", tag: made("en", "de") },
          type_label: made("@en", "@de"),
          display: { markdown: false, blocks: [{ type: "Paragraph", gap: 0, runs: [{ type: "Text", text: made("Turns material into parts.", "Macht aus Material Teile."), bold: false, italic: false }] }] },
        },
      },
    },
  ],
  axioms: [
    { group: msg("slot-subclass-of"), tokens: [name("ObjectProperty", "hasPart"), space, word("min"), space, { type: "Number", text: "1" }, space, name("Class", "Spindle")] },
    { group: msg("slot-subclass-of"), tokens: [name("ObjectProperty", "locatedIn"), space, word("value"), space, name("NamedIndividual", "Hall1")] },
    { group: msg("slot-subclass-of"), tokens: [name("DataProperty", "speed"), space, word("some"), space, name("Datatype", "xsd:integer"), punct("["), punct(">="), space, { type: "Literal", value: "5", lang: null, datatype: null, text: '"5"' }, punct("]")] },
  ],
  more_axioms: 2,
  usages: 7,
  namespace: MFG,
  paths: [],
});

const problem = (id: string, severity: Diagnostic["severity"], rest: Pick<Diagnostic, "rule" | "message" | "fixes">): Diagnostic => ({
  id,
  severity,
  locations: [{ file: "/p/acme-mfg/ontologies/mfg.ttl", line: 27, column: 5, range: null, doc: 3, axiom: null, anchor: null, view: null }],
  detail: null,
  related: [],
  suppressible: true,
  ...rest,
});
const PROBLEMS = [
  problem("d1", "Error", {
    rule: "entity.deprecated",
    message: msg("problem-deprecated", { entity: { type: "Entity", value: IRI } }),
    fixes: [{ title: msg("fix-remove-axiom"), kind: { type: "Change", components: 1 }, key: "k1", name: "k1" }],
  }),
  problem("d2", "WeakWarning", { rule: "prefix.unused", message: msg("problem-prefix-unused", { prefix: { type: "Code", value: "prov:" } }), fixes: [] }),
];

for (const look of LOOKS) {
  test(`scene_context_popup_${look.name}`, async () => {
    mockApp(look, (cmd, args) => {
      if (cmd === "view_reference") return view();
      if (cmd === "diagnostics_by_id") return PROBLEMS.filter((d) => (args.ids as string[]).includes(d.id));
      return coreMock(cmd, args);
    });
    const ws = new Workspace();
    // The next language uses the same revision, even when this comparison fails.
    onTestFinished(() => {
      clearAnswers();
      ws.stop();
    });
    ws.project = projectInfo();
    ws.current = 3;
    const hover = new Hover(() => undefined);
    await mounted(ContextPopup, { hover, revision: 4, tagClass: (doc: number) => ws.tagClass(doc), ws }, async () => {
      const anchor = document.createElement("span");
      anchor.textContent = "Machine";
      document.body.prepend(anchor);
      hover.pin(anchor, { type: "entity", iri: IRI, problems: PROBLEMS.map((d) => d.id) });
      await until(() => document.querySelector("[data-popup] .pop-iri") !== null && document.querySelectorAll("[data-popup] .ip-sev").length === PROBLEMS.length, "the popup with its problems");
      await settled();
      await shoot(page.elementLocator(document.querySelector("[data-popup]") as HTMLElement), `context-popup-${look.name}`);
    });
  });
}
