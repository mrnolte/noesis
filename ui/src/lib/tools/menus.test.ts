import { describe, expect, it } from "vitest";
import { newEntityContext, newEntityTitle } from "./menus";

describe("button + of an entity tree", () => {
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
});
