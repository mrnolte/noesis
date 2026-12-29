import { shownAt } from "../fixtures";
import { mockIPC } from "@tauri-apps/api/mocks";
import { flushSync, tick } from "svelte";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import type { DocumentView, ImportPathsView, NamespaceView, ReferenceView } from "../api/bindings";
import { clearAnswers } from "./answers";
import ContextPopup from "./ContextPopup.svelte";
import { Hover, type HoverTarget } from "./hover.svelte";
import { cleanUp, mountTest, uiSettingsOf, unmountTest } from "../../test/helpers";
import { uiSettings } from "../settings.svelte";
import { foreign } from "../i18n/i18n.svelte";

/** The user's settings of these tests, with times of their own. */
const OPEN_DELAY = 300;
beforeEach(() => {
  uiSettings.current = uiSettingsOf({ hoverOpenMs: OPEN_DELAY });
});

let component: ReturnType<typeof mountTest> | null = null;
let detach: (() => void) | null = null;

afterEach(() =>
  cleanUp({
    afterUnmount: () => {
      detach?.();
      detach = null;
      clearAnswers();
    },
  }),
);

const bfoDoc = { id: 0, name: "bfo", path: shownAt("/p/imports/bfo-2020.owl"), editable: false, dirty: false, gone: false };

const entity: ReferenceView = {
  revision: 4,
  partial: false,
  iri: "http://purl.obolibrary.org/obo/BFO_0000040",
  name: "obo:BFO_0000040",
  shown: { text: "material entity", source: foreign("From rdfs:label@en"), ambiguous: null },
  kinds: ["Class"],
  declared_in: bfoDoc,
  editable: false,
  imported_from: { doc: bfoDoc, title: "BFO 2020" },
  deprecated: true,
  annotations: [],
  axioms: [{ group: foreign("SubClass Of"), tokens: [{ type: "Entity", kind: "Class", iri: "http://purl.obolibrary.org/obo/BFO_0000004", text: "obo:BFO_0000004" }] }],
  more_axioms: 2,
  usages: 7,
  namespace: "http://purl.obolibrary.org/obo/", paths: [],
};

const iri: ReferenceView = {
  ...entity,
  iri: "http://e/o#Nowhere",
  kinds: [],
  declared_in: null,
  imported_from: null,
  deprecated: false,
  axioms: [],
  more_axioms: 0,
  usages: 0,
  namespace: "http://e/o#", paths: [],
};

const document_: DocumentView = {
  revision: 4,
  doc: bfoDoc,
  title: "BFO 2020",
  ontology_iri: "http://purl.obolibrary.org/obo/bfo.owl",
  version_iri: null,
  format: "RDF/XML",
  components: 908,
  source: { type: "Catalog", file: shownAt("/p/imports/bfo-2020.owl"), catalog: shownAt("/p/catalog-v001.xml"), line: 4 },
  cached_ms: null,
  annotations: [
    {
      id: { doc: 0, key: 1 },
      editable: false,
      cell: {
        property: { type: "Entity", kind: "AnnotationProperty", iri: "http://www.w3.org/2000/01/rdf-schema#comment", text: "rdfs:comment" },
        value: { text: "Basic Formal Ontology", value_type: { type: "Plain" }, display: { markdown: false, blocks: [{ type: "Paragraph", gap: 0, runs: [{ type: "Text", text: "Basic Formal Ontology", bold: false, italic: false }] }] }, type_label: "" },
      },
    },
  ],
};

const namespace: NamespaceView = { revision: 4, doc: { ...bfoDoc, id: 3, name: "mfg", editable: true }, prefixes: ["obo"], namespace: "http://purl.obolibrary.org/obo/", usages: 4 };

const paths: ImportPathsView = {
  revision: 4,
  iri: "http://e/a",
  doc: null,
  source: { type: "ProjectFile", file: shownAt("/p/a.ttl") },
  info: { title: null, path: "a.ttl", cached_ms: null, reason: null, referenced: null },
  paths: [
    [
      { iri: "http://e/b", doc: 1, name: "b" },
      { iri: "http://e/a", doc: null, name: "a" },
    ],
    [
      { iri: "http://e/d", doc: 2, name: "d" },
      { iri: "http://e/a", doc: null, name: "a" },
    ],
  ],
  cycle: true,
};

/** The popup's text for a reference with the attributes `attrs`, after it opened. */
async function popupFor(attrs: string, resolve: ((href: string) => Promise<HoverTarget | null>) | null = null): Promise<HTMLElement> {
  document.body.innerHTML = `<span id="r" ${attrs}>ref</span>`;
  const hover = new Hover(() => undefined, null, null, resolve);
  detach = hover.attach(document);
  component = mountTest(ContextPopup, { target: document.body, props: { hover, revision: 4, tagClass: () => "o-1" } });
  document.getElementById("r")?.dispatchEvent(new MouseEvent("pointerover", { bubbles: true }));
  await new Promise((resolve) => setTimeout(resolve, OPEN_DELAY + 20));
  for (let i = 0; i < 50 && !document.querySelector(".gpop"); i++) {
    await new Promise((resolve) => setTimeout(resolve, 5));
    await tick();
  }
  flushSync();
  const popup = document.querySelector<HTMLElement>(".gpop");
  if (!popup) throw new Error("no popup");
  return popup;
}

describe("context popup forms", () => {
  it("popup_variants", async () => {
    const asked: string[] = [];
    mockIPC((cmd, args) => {
      asked.push(cmd);
      switch (cmd) {
        case "view_reference":
          return (args as { iri: string }).iri === iri.iri ? iri : entity;
        case "view_document":
          return document_;
        case "view_namespace":
          return namespace;
        case "view_import_paths":
          return paths;
        default:
          return null;
      }
    });

    // An imported, deprecated entity: both bars, the first axioms with „+n“, the usages; Ctrl+click opens it.
    let text = (await popupFor(`class="ref" data-ref="${entity.iri}"`)).textContent ?? "";
    expect(text).toContain("Imported from BFO 2020 — Read-Only");
    expect(text).toContain("Deprecated");
    expect(text).toContain("SubClass Of obo:BFO_0000004");
    expect(text).toContain("+2");
    expect(text).toMatch(/usages\s*7/);
    expect(text).toContain("Ctrl+Click to Open");
    await unmountTest(component!);
    component = null;
    detach?.();

    // A reference with its own click handler opens with a click.
    text = (await popupFor(`class="ref" data-ref="${entity.iri}" data-click`)).textContent ?? "";
    expect(text).toContain("Click to Open");
    expect(text).not.toContain("Ctrl+Click");
    await unmountTest(component!);
    component = null;
    detach?.();

    // An IRI that is no entity.
    text = (await popupFor(`class="ref" data-ref="${iri.iri}"`)).textContent ?? "";
    expect(text).toContain("Resource — Not in the Ontology Signature");
    expect(text).toContain("http://e/o#");
    expect(text).not.toContain("usages");
    await unmountTest(component!);
    component = null;
    detach?.();

    // An ontology: title, where it comes from as one sentence with the file, its annotations;
    // no kind in words, the badge says it, the name opens it.
    const pop = await popupFor(`class="ont ref" data-doc="0"`);
    text = pop.textContent ?? "";
    expect(text).toContain("BFO 2020");
    expect(text).toContain("Resolved via Catalog (catalog-v001.xml)");
    expect(text).toContain("/p/imports/bfo-2020.owl");
    expect(text).not.toMatch(/Status|Loaded|Ontology · /);
    expect(text).toContain("Basic Formal Ontology");
    const badge = pop.querySelector(".kb");
    expect(badge?.getAttribute("title") ?? badge?.getAttribute("data-tip")).toBe("Ontology (RDF/XML)");
    expect(pop.querySelector(".pop-name")?.getAttribute("data-doc")).toBe("0");
    expect(pop.querySelector(`.pop-iri [data-href="${document_.ontology_iri}"]`)?.classList.contains("pop-self")).toBe(true);
    expect([...pop.querySelectorAll("[data-file]")].map((e) => e.getAttribute("data-file"))).toEqual(["/p/catalog-v001.xml", "/p/imports/bfo-2020.owl"]);
    await unmountTest(component!);
    component = null;
    detach?.();

    // A namespace of a prefix.
    text = (await popupFor(`class="ref" data-ns="http://purl.obolibrary.org/obo/" data-ns-doc="3" data-href="http://purl.obolibrary.org/obo/"`)).textContent ?? "";
    expect(text).toContain("obo:");
    expect(text).toContain("4 IRIs of mfg");
    await unmountTest(component!);
    component = null;
    detach?.();

    // An import: every path, the cycle marked.
    text = (await popupFor(`data-import="http://e/a" data-import-doc="5"`)).textContent ?? "";
    expect(text).toContain("2 Import Paths");
    expect(text).toContain("b › a");
    expect(text).toContain("d › a");
    expect(text).toContain("Import Cycle");
    // Answers are cached per revision across popups.
    expect(asked).toEqual(["view_reference", "view_reference", "view_document", "view_namespace", "view_import_paths"]);
  });

  it("hover_targets_of_imports_and_namespaces", () => {
    document.body.innerHTML = `<span id="i" data-import="http://e/a" data-import-doc="5" data-doc="2">a</span>
      <span id="n" data-ns="http://e/" data-ns-doc="3" data-href="http://e/">ns</span>`;
    const opened: HoverTarget[] = [];
    const hover = new Hover((t) => opened.push(t));
    detach = hover.attach(document);
    document.getElementById("i")?.dispatchEvent(new MouseEvent("click", { bubbles: true, ctrlKey: true }));
    expect(opened).toEqual([{ type: "import", doc: 5, iri: "http://e/a" }]);
  });
});

describe("annotations and swapping in the popup", () => {
  const many = (n: number) =>
    Array.from({ length: n }, (_, i) => ({
      ...document_.annotations[0],
      id: { doc: 0, key: 10 + i },
      cell: {
        ...document_.annotations[0].cell,
        value: {
          ...document_.annotations[0].cell.value,
          display: { markdown: false, blocks: [{ type: "Paragraph" as const, gap: 0, runs: [{ type: "Text" as const, text: `v${i}`, bold: false, italic: false }] }] },
        },
      },
    }));

  it("annotations_more", async () => {
    mockIPC((cmd) => (cmd === "view_document" ? { ...document_, annotations: many(10) } : null));
    const pop = await popupFor(`class="ont ref" data-doc="0"`);
    const line = [...pop.querySelectorAll(".pl")].find((l) => l.textContent?.includes("rdfs:comment"));
    expect(line?.textContent).toContain("v0 · v1");
    expect(line?.textContent).toContain("v6");
    expect(line?.textContent).not.toContain("v7");
    const more = line?.querySelector<HTMLButtonElement>(".more");
    expect(more?.textContent).toBe("+3 More");
    more?.click();
    flushSync();
    expect(line?.textContent).toContain("v9");
    expect(line?.querySelector(".more")).toBeNull();
  });

  it("popup_back_and_footer", async () => {
    mockIPC((cmd, args) => {
      if (cmd === "view_document") return document_;
      if (cmd === "view_reference") return { ...entity, iri: (args as { iri: string }).iri };
      return null;
    });
    const pop = await popupFor(`class="ont ref" data-doc="0"`, async (href) => ({ type: "entity", iri: href }));
    expect(pop.querySelector(".pop-f")?.textContent).toBe("Click to Show Here · Ctrl+Click to Open");
    expect(pop.querySelector(".back")).toBeNull();
    // A click on the ontology IRI in it shows that (here: an entity) in its place.
    pop.querySelector<HTMLElement>(".pop-iri .ref")?.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true }));
    for (let i = 0; i < 50 && !document.querySelector(".gpop .back"); i++) {
      await new Promise((resolve) => setTimeout(resolve, 5));
      await tick();
    }
    flushSync();
    expect(document.querySelector(".gpop")?.textContent).toContain("Imported from BFO 2020");
    document.querySelector<HTMLButtonElement>(".gpop .back")?.click();
    flushSync();
    await tick();
    expect(document.querySelector(".gpop")?.textContent).toContain("Basic Formal Ontology");
    expect(document.querySelector(".gpop .back")).toBeNull();
  });
});
