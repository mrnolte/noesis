import { describe, expect, it, vi } from "vitest";
import type { MenuEntry } from "../shell/menu";
import { entityMenu, fileMenu, kindMenu, newEntityContext, newEntityTitle, newFileMenu } from "./menus";

const labels = (entries: MenuEntry[]) =>
  entries.map((e) => (e.kind === "separator" ? "—" : e.kind === "item" ? (e.disabled ? `(${e.label})` : e.label) : e.label));

describe("tool window menus", () => {
  it("entity_menu_one_and_many", () => {
    const act = vi.fn();
    expect(labels(entityMenu([{ iri: "http://e/A", kind: "Class" }], act))).toEqual(["Open", "Open to the Right", "—", "New Subclass…", "—", "Copy IRI", "—", "Delete…"]);
    expect(labels(entityMenu([{ iri: "http://e/p", kind: "ObjectProperty" }], act))).toContain("New Subproperty…");
    // Individuals and datatypes have no parent to make something below.
    expect(labels(entityMenu([{ iri: "http://e/i", kind: "NamedIndividual" }], act))).not.toContain("New Subclass…");
    // Several: no „New …“, the parent would not be clear.
    const many = entityMenu(
      [
        { iri: "http://e/A", kind: "Class" },
        { iri: "http://e/B", kind: "Class" },
      ],
      act,
    );
    expect(labels(many)).toEqual(["Open 2 in Tabs", "—", "Copy 2 IRIs", "—", "Delete 2 Entities…"]);
    expect(labels(kindMenu("DataProperty", act))).toEqual(["New Data Property…"]);
    const sub = entityMenu([{ iri: "http://e/A", kind: "Class" }], act).find((e) => e.kind === "item" && e.label === "New Subclass…");
    if (sub?.kind === "item") sub.run();
    expect(act).toHaveBeenCalledWith({ type: "newBelow", kind: "Class" });
  });

  it("new_entity_context_from_the_focused_entity", () => {
    // A class or property: below it, kind fixed.
    const below = newEntityContext({ iri: "http://e/Agent", kind: "Class", name: "BFO:Agent" }, "ObjectProperty");
    expect(below).toEqual({ type: "below", kind: "Class", parent: "http://e/Agent", name: "BFO:Agent" });
    expect(newEntityTitle(below)).toBe("New Subclass of BFO:Agent");
    expect(newEntityTitle(newEntityContext({ iri: "http://e/p", kind: "DataProperty", name: "p" }, "Class"))).toBe("New Subproperty of p");
    // An individual or datatype: another of its kind.
    expect(newEntityContext({ iri: "http://e/i", kind: "NamedIndividual", name: "i" }, "Class")).toEqual({ type: "kind", kind: "NamedIndividual" });
    // Nothing: the kind given, which the dialog lets the user change.
    expect(newEntityContext(null, "Datatype")).toEqual({ type: "any", kind: "Datatype" });
    expect(newEntityTitle({ type: "any", kind: "Datatype" })).toBe("New Datatype");
  });

  it("file_menu_one_and_many", () => {
    const act = vi.fn();
    expect(labels(fileMenu([{ path: "a.ttl", folder: false }], act))).toEqual(["Open", "Reveal in Explorer", "—", "Copy Path", "—", "Delete…"]);
    expect(
      labels(
        fileMenu(
          [
            { path: "a.ttl", folder: false },
            { path: "docs", folder: true },
            { path: "b.ttl", folder: false },
          ],
          act,
        ),
      ),
    ).toEqual(["Open 2 Files", "—", "Copy 3 Paths", "—", "Delete 3 Files…"]);
    expect(labels(fileMenu([{ path: "docs", folder: true }], act))[0]).toBe("(Open)");
  });

  it("new_file_menu_invokes_the_selected_kind", () => {
    const act = vi.fn();
    const menu = newFileMenu(act);
    expect(labels(menu)).toEqual(["Ontology…", "Folder…", "Text File…", "Catalog…"]);
    const catalog = menu[3];
    if (catalog.kind === "item") catalog.run();
    expect(act).toHaveBeenCalledWith("Catalog");
  });
});
