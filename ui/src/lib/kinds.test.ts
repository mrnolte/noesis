import type { EntityKindDto } from "./api/bindings";
import { mockIPC } from "@tauri-apps/api/mocks";
import { describe, expect, it } from "vitest";
import { Workspace } from "./shell/workspace.svelte";
import { msg, oneOf, worded } from "./i18n/i18n.svelte";
import { badgeLetter, hasBelow, KIND_ORDER, kindLabel, pluralOf } from "./kinds";
import { TOOLS } from "./tools/layout.svelte";
import { titleOf } from "./actions/action";
import { newOfKind } from "./actions/tree";
import { newEntityTitle } from "./tools/menus";

describe("kinds", () => {
  it("every_kind_is_listed_exactly_once", () => {
    const kinds: EntityKindDto[] = ["AnnotationProperty", "Class", "DataProperty", "Datatype", "NamedIndividual", "ObjectProperty"];
    expect([...KIND_ORDER].sort()).toEqual(kinds);
  });

  it("menus_dialog_titles_and_tool_windows_name_kinds_from_one_table", () => {
    mockIPC(() => null);
    const ws = new Workspace();
    for (const kind of KIND_ORDER) {
      expect(titleOf(newOfKind, { ws, kind }, "windows")).toBe(`New ${kindLabel(kind)}…`);
      expect(newEntityTitle({ type: "kind", kind })).toBe(`New ${kindLabel(kind)}`);
      expect(TOOLS.find((tool) => tool.kind === kind)?.title).toEqual(pluralOf(kind));
    }
    expect(titleOf(newOfKind, { ws, kind: "ObjectProperty" }, "windows")).toBe("New Object Property…");
    expect(kindLabel("NamedIndividual")).toBe("Individual");
    expect(worded(msg("kind-new-below-asking", { kind: oneOf("DataProperty") }))).toBe("New Subproperty…");
    expect(KIND_ORDER.filter(hasBelow)).toEqual(["Class", "ObjectProperty", "DataProperty", "AnnotationProperty"]);
    expect(newEntityTitle({ type: "below", kind: "Class", parent: "http://e/A", name: "A" })).toBe("New Subclass of A");
    expect(worded(pluralOf("AnnotationProperty"))).toBe("Annotation Properties");
  });

  it("entity_kinds_and_iris_have_letters_ontologies_and_files_icons", () => {
    expect(KIND_ORDER.map(badgeLetter)).toEqual(["C", "O", "D", "A", "I", "T"]);
    expect(badgeLetter("Iri")).toBe("#");
    expect(badgeLetter("Ontology")).toBe("");
    expect(badgeLetter("File")).toBe("");
  });
});
