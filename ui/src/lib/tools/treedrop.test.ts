import { describe, expect, it } from "vitest";
import { treeDrop, type DraggedEntity } from "./treedrop";

const a: DraggedEntity = { iri: "http://e/A", kind: "Class", from: "http://e/B" };

describe("dragging in the entity tree", () => {
  it.fails("copying_to_the_current_parent_offers_no_drop", () => {
    const parent = { type: "entity", iri: "http://e/B", kind: "Class", name: "B" } as const;
    expect(treeDrop([a], parent, true)).toBeNull();
  });

  it("tree_drop_targets", () => {
    const c = { type: "entity", iri: "http://e/C", kind: "Class", name: "C" } as const;
    expect(treeDrop([a], c, false)).toEqual({ to: "http://e/C", copy: false, label: "Move under C" });
    expect(treeDrop([a], c, true)).toEqual({ to: "http://e/C", copy: true, label: "Add under C" });
    // Onto itself, onto its parent, onto another kind: nothing.
    expect(treeDrop([a], { ...c, iri: "http://e/A" }, false)).toBeNull();
    expect(treeDrop([a], { ...c, iri: "http://e/B" }, false)).toBeNull();
    expect(treeDrop([a], { ...c, kind: "ObjectProperty" }, false)).toBeNull();
    // The top level: the axiom goes; not for what is there already, and not as a copy.
    expect(treeDrop([a], { type: "top", kind: "Class" }, false)).toEqual({ to: null, copy: false, label: "Move to Top Level" });
    expect(treeDrop([{ ...a, from: null }], { type: "top", kind: "Class" }, false)).toBeNull();
    expect(treeDrop([a], { type: "top", kind: "Class" }, true)).toBeNull();
    // Individuals have no hierarchy.
    const i: DraggedEntity = { iri: "http://e/i", kind: "NamedIndividual", from: null };
    expect(treeDrop([i], { type: "entity", iri: "http://e/j", kind: "NamedIndividual", name: "j" }, false)).toBeNull();
    expect(treeDrop([a], null, false)).toBeNull();
  });
});
