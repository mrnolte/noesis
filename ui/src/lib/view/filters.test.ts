// Fixes and settings after the user's review of the filters and tables.

import { shownAt } from "../fixtures";
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { flushSync } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import OntologyChooser from "../shell/OntologyChooser.svelte";
import { FieldEdit, FieldEdits } from "./fieldedits.svelte";
import { entityScope, everything, filters, scopeFrom, scopeMenu, scopeTo, shownChosen, toggled, type ScopeSetting } from "../shell/scope";
import { Workspace } from "../shell/workspace.svelte";
import type { DocumentInfo, Row } from "../api/bindings";
import { onlyDocuments, onlyRows, type Arranged } from "./model";
import { cleanUp, mountTest } from "../../test/helpers";


afterEach(() => cleanUp());

describe("add flicker", () => {
  it("ui_edit_field_stays_until_the_view_shows_the_change", async () => {
    mockWindows("main");
    mockIPC(() => ({ revision: 2, effect: true, renamed: [] }));
    let release: () => void = () => {};
    const gate = new Promise<void>((resolve) => (release = resolve));
    const view = { live: true, revision: () => 1, here: () => true, settled: () => gate };
    const field = new FieldEdit(new FieldEdits(() => true), { type: "Prefix", doc: 0, name: null }, view);
    let done = false;
    const edit = field.send({ type: "Prefix", name: "a", namespace: "http://a/" }).then((r) => {
      done = true;
      return r;
    });
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(done).toBe(false);
    release();
    expect(await edit).toBeNull();
  });
});

const docs = [
  { id: 1, path: shownAt("C:/p/main.ttl", "C:/p"), key: "main.ttl", format: "Turtle", keeps_text: true, origin: { type: "Project" } },
  { id: 2, path: shownAt("C:/p/lib.ttl", "C:/p"), key: "lib.ttl", format: "Turtle", keeps_text: true, origin: { type: "Project" } },
] as unknown as DocumentInfo[];

describe("filter by ontology", () => {
  it("scope_menu_has_one_entry_for_chosen_ontologies_that_always_opens_the_popup", () => {
    let setting: ScopeSetting = { mode: "Chosen", chosen: [2] };
    let opened = 0;
    const entries = () => scopeMenu("Filter", setting, (next) => (setting = next), () => opened++);
    const items = () => entries().flatMap((e) => (e.kind === "item" ? [e] : []));
    expect(items().map((e) => e.label)).toEqual(["Show Everything", "Import Closure of Current Ontology", "Current Ontology Only", "Choose Ontologies…"]);
    const choose = items()[3];
    // The menu stays open beside the popup.
    expect(choose.keepOpen).toBe(true);
    expect(items().slice(0, 3).every((e) => !e.keepOpen)).toBe(true);
    expect(choose.checked).toBe("●");
    // Clicked while it is active: the popup opens again.
    choose.run();
    choose.run();
    expect(opened).toBe(2);
    items()[2].run();
    expect(setting.mode).toBe("Current");
    expect(entityScope(setting, 1)).toEqual({ mode: "Current", current: 1, chosen: [2] });
  });

  it("chooser_toggles_several_ontologies_and_stays_open", () => {
    expect(toggled(everything(), 1)).toEqual({ mode: "Chosen", chosen: [1] });
    expect(toggled({ mode: "Chosen", chosen: [1] }, 2)).toEqual({ mode: "Chosen", chosen: [1, 2] });
    expect(toggled({ mode: "Chosen", chosen: [1, 2] }, 1)).toEqual({ mode: "Chosen", chosen: [2] });
  });

  it("a_remembered_choice_that_is_not_shown_is_not_toggled_off", () => {
    // Another mode keeps the choice for going back, but shows nothing ticked: a click ticks just that one.
    for (const mode of ["All", "Closure", "Current"] as const) {
      expect(toggled({ mode, chosen: [1] }, 1)).toEqual({ mode: "Chosen", chosen: [1] });
      expect(toggled({ mode, chosen: [1, 2] }, 3)).toEqual({ mode: "Chosen", chosen: [3] });
      expect(shownChosen({ mode, chosen: [1] })).toEqual([]);
    }
    expect(shownChosen({ mode: "Chosen", chosen: [1] })).toEqual([1]);
    expect(toggled(toggled({ mode: "All", chosen: [1] }, 1), 1)).toEqual({ mode: "Chosen", chosen: [] });
  });

  it("the_chooser_ticks_what_a_click_toggles", () => {
    mockIPC(() => null);
    mockWindows("main");
    const ws = new Workspace();
    ws.project = {
      revision: 1,
      root: "/p",
      name: "p",
      has_settings: false,
      current: 1,
      documents: [1, 2].map((id) => ({ id, path: shownAt(`/p/${id}.ttl`), key: `${id}.ttl`, name: `${id}`, format: "Turtle", keeps_text: true, origin: { type: "Project" as const } })),
    };
    let setting: ScopeSetting = { mode: "All", chosen: [1] };
    mountTest(OntologyChooser, {
      target: document.body,
      props: {
        ws,
        chooser: { title: "Choose", get: () => setting, set: (next) => (setting = next), x: 20, y: 20, menu: null },
        onclose: () => {},
      },
    });
    flushSync();
    const option = document.querySelector<HTMLButtonElement>('[role="checkbox"]')!;
    expect(option.getAttribute("aria-checked")).toBe("false");
    option.click();
    expect(setting).toEqual({ mode: "Chosen", chosen: [1] });
  });

  it("scope_is_saved_by_path_and_found_again", () => {
    const saved = scopeTo({ mode: "Chosen", chosen: [2] }, docs);
    expect(saved).toEqual({ mode: "Chosen", chosen: ["lib.ttl"] });
    const moved = docs.map((d) => ({ ...d, id: d.id + 10 })) as DocumentInfo[];
    expect(scopeFrom(saved, moved)).toEqual({ mode: "Chosen", chosen: [12] });
    expect(scopeFrom({ mode: "Nonsense", chosen: [] }, docs)?.mode).toBe("All");
    expect(scopeFrom(null, docs)).toBeNull();
  });

  it("main_menu_filter_replaces_own_settings", () => {
    const ws = new Workspace();
    ws.toolScopes.classes = { mode: "Current", chosen: [] };
    ws.tabScopes["t3"] = { mode: "Current", chosen: [] };
    expect(ws.treeScope("classes").mode).toBe("Current");
    ws.setAllScopes({ mode: "Closure", chosen: [] });
    expect(ws.treeScope("classes").mode).toBe("Closure");
    expect(ws.axiomsScope("t3").mode).toBe("Closure");
  });
});

describe("axiom filter", () => {
  const row = (doc: number) => ({ id: { doc, key: 1 }, provenance: { doc, inferred: false, editable: true, outside: doc === 2 } }) as unknown as Row;
  const view = {
    sections: [{ id: "annotations", title: "Annotations", groups: [{ id: "annotations", title: "Annotations", bare: true, add: null, entries: [{ type: "row", row: row(1) }, { type: "row", row: row(2) }] }] }],
  } as unknown as Arranged;

  it("axioms_of_other_ontologies_are_left_out", () => {
    const kept = onlyDocuments(view, new Set([2]));
    const entries = kept.sections[0].groups[0].entries;
    expect(entries).toHaveLength(1);
    expect(entries[0].type === "row" && entries[0].row.provenance.doc).toBe(2);
    expect(onlyDocuments(view, null)).toBe(view);
    expect(view.sections[0].groups[0].entries).toHaveLength(2);
  });

  it("closure_filter_hides_the_rows_outside_and_says_so", () => {
    // The view has the rows outside the import closure too; the filter leaves them out.
    const kept = onlyRows(view, (r) => !r.provenance.outside);
    expect(kept.sections[0].groups[0].entries).toHaveLength(1);
    expect(filters({ mode: "Closure", chosen: [] })).toBe(true);
    expect(filters(everything())).toBe(false);
  });

  it("a_chooser_cannot_set_the_filter_after_its_tab_was_closed", () => {
    const ws = new Workspace();
    ws.project = { revision: 1, root: "C:/p", documents: docs, current: 1, name: "p", has_settings: true };
    ws.openTab({ type: "ontology", doc: 1 });
    const tab = ws.active!;
    const choose = ws.axiomFilterMenu(tab).find((entry) => entry.kind === "item" && entry.label.includes("Choose"));
    if (choose?.kind !== "item") throw new Error("no chooser menu entry");
    choose.run();
    const asked = ws.dialog.find("chooseOntologies")?.value;
    if (!asked) throw new Error("no chooser");
    ws.closeTab(tab);
    ws.openTab({ type: "ontology", doc: 1 });
    asked.set({ mode: "Chosen", chosen: [1] });
    expect(ws.axiomsScope(tab)).toEqual(everything());
  });

  it("chooser_popup_lists_all_ontologies_and_stays_open_on_toggling", () => {
    mockWindows("main");
    mockIPC(() => null);
    const ws = new Workspace();
    ws.project = { revision: 1, root: "C:/p", documents: docs, current: 1, name: "p", has_settings: true };
    const setting = () => ws.treeScope("classes");
    let closed = false;
    ws.chooseOntologies("Show Entities Declared In", setting, (next) => (ws.toolScopes.classes = next));
    const asked = ws.dialog.find("chooseOntologies");
    if (!asked) throw new Error("no chooser");
    mountTest(OntologyChooser, { target: document.body, props: { ws, chooser: asked.value, onclose: () => (closed = true) } });
    flushSync();
    const items = () => [...document.querySelectorAll<HTMLElement>("[role='group'] .mi")];
    expect(items().map((e) => e.textContent?.trim())).toEqual(["main", "lib"]);
    items()[0].click();
    items()[1].click();
    flushSync();
    expect(setting()).toEqual({ mode: "Chosen", chosen: [1, 2] });
    expect(items().map((e) => e.getAttribute("aria-checked"))).toEqual(["true", "true"]);
    expect(closed).toBe(false);
    items()[0].click();
    expect(setting().chosen).toEqual([2]);
  });
});
