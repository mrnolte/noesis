import { mockIPC } from "@tauri-apps/api/mocks";
import { describe, expect, it } from "vitest";
import { Workspace } from "./shell/workspace.svelte";
import { badgeLetter, belowLabel, KIND_ORDER, KINDS, kindLabel } from "./kinds";
import { TOOLS } from "./tools/layout.svelte";
import { newOfKind } from "./actions/tree";
import { newEntityTitle } from "./tools/menus";

describe("kinds", () => {
  it("every_kind_is_listed_exactly_once", () => {
    expect([...KIND_ORDER].sort()).toEqual(Object.keys(KINDS).sort());
    expect(new Set(KIND_ORDER).size).toBe(KIND_ORDER.length);
  });

  it("menus_dialog_titles_and_tool_windows_name_kinds_from_one_table", () => {
    mockIPC(() => null);
    const ws = new Workspace();
    for (const kind of KIND_ORDER) {
      expect(newOfKind.title?.({ ws, kind }, "windows")).toBe(`New ${KINDS[kind].name}…`);
      expect(newEntityTitle({ type: "kind", kind })).toBe(`New ${KINDS[kind].name}`);
      expect(belowLabel(kind)).toBe(KINDS[kind].sub === null ? null : `New ${KINDS[kind].sub}…`);
      expect(TOOLS.find((tool) => tool.kind === kind)?.title).toBe(KINDS[kind].plural);
      expect(kindLabel(kind)).toBe(KINDS[kind].name);
    }
    expect(newOfKind.title?.({ ws, kind: "ObjectProperty" }, "windows")).toBe("New Object Property…");
    expect(belowLabel("DataProperty")).toBe("New Subproperty…");
    expect(belowLabel("NamedIndividual")).toBeNull();
    expect(newEntityTitle({ type: "below", kind: "Class", parent: "http://e/A", name: "A" })).toBe("New Subclass of A");
    expect(TOOLS.find((tool) => tool.kind === "AnnotationProperty")?.title).toBe("Annotation Properties");
  });

  it("entity_kinds_and_iris_have_letters_ontologies_and_files_icons", () => {
    expect(KIND_ORDER.map(badgeLetter)).toEqual(["C", "O", "D", "A", "I", "T"]);
    expect(badgeLetter("Iri")).toBe("#");
    expect(badgeLetter("Ontology")).toBe("");
    expect(badgeLetter("File")).toBe("");
  });
});
