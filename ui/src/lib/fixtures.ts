// Typed sample answers of the core for the tests. They are checked against the generated bindings, so a changed
// Rust type breaks them at `pnpm check`.

import type { AxiomIdDto, EntityPatch, EntityView, Group, OntologyView, Row, ShownPath, TokenDto } from "./api/bindings";
import { msg } from "./i18n/i18n.svelte";

const space: TokenDto = { type: "Space", text: " " };

/** `path` as the core shows it in the project with the folder `root`, by default the project of the scenes; lexical,
 *  as the paths of the fixtures are. */
export function shownAt(path: string, root = "/p/acme-mfg"): ShownPath {
  return { path, relative: path.startsWith(`${root}/`) ? path.slice(root.length + 1) : null };
}

export function entity(text: string, iri: string): TokenDto {
  return { type: "Entity", kind: "Class", iri, text };
}

export function row(key: number, tokens: TokenDto[], editable = true, doc = 3): Row {
  return {
    id: { doc, key },
    provenance: { doc, inferred: false, editable, outside: false },
    tokens,
    stale: null,
    fields: [],
    annotation: null,
    annotations: [],
    owners: [],
  };
}

/** `row` with an expression field holding the text it shows (the core offers it for editable description rows). */
export function expr(row: Row): Row {
  return { ...row, fields: [{ kind: "Expression", text: row.tokens.map((t) => t.text).join("") }] };
}

/** The patch the core sends for `view` with the rows of `ids`. */
export function patchOf(view: EntityView, ids: AxiomIdDto[]): EntityPatch {
  const wanted = new Set(ids.map((id) => `${id.doc}:${id.key}`));
  return {
    revision: view.revision,
    iri: view.iri,
    name: view.name,
    shown: view.shown,
    kinds: view.kinds,
    editable: view.editable,
    imported_from: view.imported_from,
    documents: view.documents,
    outside: view.outside,
    sections: view.sections.map((s) => ({
      id: s.id,
      title: s.title,
      groups: s.groups.map((g) => ({ id: g.id, title: g.title, add: g.add, ids: g.rows.map((r) => r.id) })),
    })),
    rows: view.sections.flatMap((s) => s.groups.flatMap((g) => g.rows.filter((r) => wanted.has(`${r.id.doc}:${r.id.key}`)))),
  };
}

const mfg = "https://w3id.org/acme/mfg#";
const bfo = "http://purl.obolibrary.org/obo/";

/** An entity view without the ids of its groups, which `withIds` takes from their rows. */
type Draft = Omit<EntityView, "sections"> & { sections: { id: string; title: Group["title"]; groups: Omit<Group, "ids">[] }[] };

/** `view` with the ids of each group from its rows (all rows come with a short view). */
export function withIds(view: Draft): EntityView {
  return {
    ...view,
    sections: view.sections.map((s) => ({ ...s, groups: s.groups.map((g) => ({ ...g, ids: g.rows.map((r) => r.id) })) })),
  };
}

export function machineView(revision = 4): EntityView {
  return withIds({
    revision,
    partial: false,
    iri: `${mfg}Machine`,
    name: "Machine",
    shown: { text: "Machine", source: msg("name-from-fragment"), ambiguous: null },
    kinds: ["Class"],
    editable: true,
    imported_from: null,
    outside: [],
    documents: [
      { id: 0, name: "bfo-2020", path: shownAt("/p/imports/bfo-2020.owl"), editable: false, dirty: false, gone: false },
      { id: 3, name: "mfg", path: shownAt("/p/ontologies/mfg.ttl"), editable: true, dirty: false, gone: false },
    ],
    sections: [
      {
        id: "declarations",
        title: msg("section-declarations"),
        groups: [
          {
            id: "declarations",
            title: msg("section-declarations"),
            add: null,
            rows: [
              row(137, [
                { type: "Keyword", text: "Declaration" },
                { type: "Punct", text: "(" },
                { type: "Keyword", text: "Class" },
                { type: "Punct", text: "(" },
                entity("Machine", `${mfg}Machine`),
                { type: "Punct", text: ")" },
                { type: "Punct", text: ")" },
              ]),
            ],
          },
        ],
      },
      {
        id: "description",
        title: msg("section-description"),
        groups: [
          { id: "class.equivalentTo", title: msg("slot-equivalent-to"), add: null, rows: [] },
          {
            id: "class.subClassOf",
            title: msg("slot-subclass-of"),
            add: null,
            rows: [
              expr(row(86, [entity("Asset", `${mfg}Asset`)])),
              {
                ...expr(row(187, [
                  entity("bfo:BFO_0000178", `${bfo}BFO_0000178`),
                  space,
                  { type: "Keyword", text: "some" },
                  space,
                  entity("Controller", `${mfg}Controller`),
                ])),
                stale: { line: 337 },
              },
            ],
          },
        ],
      },
      {
        id: "usages",
        title: msg("section-usages"),
        groups: [
          {
            id: "usages",
            title: msg("section-usages"),
            add: null,
            rows: [
              {
                ...row(
                  12,
                  [
                    entity("bfo:BFO_0000040", `${bfo}BFO_0000040`),
                    space,
                    { type: "Keyword", text: "SubClassOf" },
                    space,
                    entity("Machine", `${mfg}Machine`),
                  ],
                  false,
                  0,
                ),
                owners: [{ type: "Entity", iri: `${bfo}BFO_0000040`, kind: "Class", text: "bfo:BFO_0000040" }],
              },
              {
                ...row(140, [entity("CNCMachine", `${mfg}CNCMachine`), space, { type: "Keyword", text: "SubClassOf" }, space, entity("Machine", `${mfg}Machine`)]),
                owners: [{ type: "Entity", iri: `${mfg}CNCMachine`, kind: "Class", text: "CNCMachine" }],
              },
              {
                ...row(141, [entity("Machine", `${mfg}Machine`), space, { type: "Keyword", text: "and" }, space, entity("Spindle", `${mfg}Spindle`)]),
                owners: [{ type: "Document", doc: 3, name: "mfg", part: "GeneralClassAxioms" }],
              },
            ],
          },
        ],
      },
    ],
  });
}

export function mfgView(revision = 4): OntologyView {
  return {
    revision,
    partial: false,
    doc: { id: 3, name: "mfg", path: shownAt("/p/ontologies/mfg.ttl"), editable: true, dirty: false, gone: false },
    format: "Turtle",
    reorder: { type: "Keeps" },
    source: null,
    cached_ms: null,
    header: {
      ontology_iri: "https://w3id.org/acme/mfg",
      version_iri: "https://w3id.org/acme/mfg/2.3.0",
      annotations: [
        row(5, [
          {
            type: "Entity",
            kind: "AnnotationProperty",
            iri: "http://purl.org/dc/terms/title",
            text: "dcterms:title",
          },
          space,
          {
            type: "Literal",
            value: "ACME Manufacturing Ontology",
            lang: "en",
            datatype: null,
            text: '"ACME Manufacturing Ontology"@en',
          },
        ]),
      ],
      metrics: [
        { name: msg("metric-axioms"), value: 249 },
        { name: msg("metric-classes"), value: 25 },
      ],
    },
    imports: [
      {
        row: row(1, [
          {
            type: "Iri",
            iri: `${bfo}bfo/2020/bfo.owl`,
            text: `<${bfo}bfo/2020/bfo.owl>`,
          },
        ]),
        iri: `${bfo}bfo/2020/bfo.owl`,
        resolved: 0,
        source: { type: "Catalog", file: shownAt("/p/imports/bfo-2020.owl"), catalog: shownAt("/p/catalog-v001.xml"), line: 4 },
        info: { title: "BFO 2020", path: "imports/bfo-2020.owl", cached_ms: null, reason: null, referenced: 9 },
      },
    ],
    indirect_imports: [
      {
        iri: "http://example.org/c",
        resolved: 7,
        via: ["http://example.org/b", "http://example.org/c"],
        paths: [
          ["http://example.org/b", "http://example.org/c"],
          ["http://example.org/d", "http://example.org/c"],
        ],
        cycle: false,
        source: { type: "ProjectFile", file: shownAt("/p/c.ttl") },
        info: { title: "C", path: "c.ttl", cached_ms: null, reason: null, referenced: 2 },
      },
      {
        iri: "http://example.org/a",
        resolved: 3,
        via: ["http://example.org/b", "http://example.org/c", "http://example.org/a"],
        paths: [["http://example.org/b", "http://example.org/c", "http://example.org/a"]],
        cycle: true,
        source: { type: "ProjectFile", file: shownAt("/p/ontologies/mfg.ttl") },
        info: { title: null, path: null, cached_ms: null, reason: null, referenced: null },
      },
    ],
    prefixes: [
      { name: "", namespace: mfg, usages: 47, built_in: false },
      { name: "bfo", namespace: bfo, usages: 4, built_in: false },
    ],
    general_class_axiom_ids: [{ doc: 3, key: 247 }],
    general_class_axioms: [
      row(247, [
        entity("Machine", `${mfg}Machine`),
        space,
        { type: "Keyword", text: "and" },
        space,
        entity("Spindle", `${mfg}Spindle`),
        space,
        { type: "Keyword", text: "SubClassOf" },
        space,
        entity("CNCMachine", `${mfg}CNCMachine`),
      ]),
    ],
    documents: [
      { id: 0, name: "bfo-2020", path: shownAt("/p/imports/bfo-2020.owl"), editable: true, dirty: false, gone: false },
      { id: 3, name: "mfg", path: shownAt("/p/ontologies/mfg.ttl"), editable: true, dirty: false, gone: false },
    ],
  };
}
