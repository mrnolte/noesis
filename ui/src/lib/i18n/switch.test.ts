// What is open when the language changes: what stands on the page is worded anew, also where no component words it (in
// the editor), and a menu whose entries were made for the click that opened it closes.

import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { flushSync } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import type { EntityView, OntologyView } from "../api/bindings";
import { messageOf } from "../api/core";
import { machineView, mfgView, patchOf } from "../fixtures";
import { uiSettings } from "../settings.svelte";
import { Workspace } from "../shell/workspace.svelte";
import TabBar from "../shell/TabBar.svelte";
import { sourceName } from "../row/resolution";
import { addDrafts, drafts } from "../source/drafts";
import { NotTaken } from "../source/input";
import SourceEditor from "../source/SourceEditor.svelte";
import TextEditor from "../text/TextEditor.svelte";
import ViewTab from "../view/ViewTab.svelte";
import { fieldError } from "../view/context";
import { arrangeEntity, arrangeOntology } from "../view/model";
import { cleanUp, mountTest, uiSettingsOf, until } from "../../test/helpers";
import { t, worded } from "./i18n.svelte";

let ws: Workspace | null = null;
afterEach(() =>
  cleanUp({
    afterUnmount: () => {
      ws?.stop();
      ws = null;
    },
  }),
);

function speak(language: "English" | "German") {
  uiSettings.current = uiSettingsOf({ language });
  flushSync();
}

/** A workspace of the ontology 3 whose core gives `answers`, with a tab that shows `target`. */
function workspace(answers: Record<string, (args: Record<string, unknown>) => unknown>, target: Parameters<Workspace["openTab"]>[0]) {
  mockWindows("main");
  mockIPC((cmd, args) => answers[cmd]?.((args ?? {}) as Record<string, unknown>) ?? null, { shouldMockEvents: true });
  const w = new Workspace();
  ws = w;
  w.project = { revision: 4, root: "/p", documents: [], current: 3, name: "p", has_settings: true };
  w.current = 3;
  w.openTab(target);
  const tab = w.tab(w.active);
  if (!tab) throw new Error("no tab");
  return { ws: w, tab };
}

async function showEntity(view: EntityView) {
  const props = workspace(
    { view_entity: () => view, view_entity_patch: ({ ids }) => patchOf(view, ids as { doc: number; key: number }[]) },
    { type: "entity", iri: view.iri },
  );
  mountTest(ViewTab, { target: document.body, props });
  await until(() => document.querySelector('[data-row="r:3:86"]') !== null);
}

async function showOntology(view: OntologyView, editable = true) {
  const props = workspace(
    { view_ontology: () => view, value_types: () => ({ revision: view.revision, languages: ["de"], datatypes: [] }) },
    { type: "ontology", doc: 3 },
  );
  props.ws.know([{ ...view.doc, editable }]);
  mountTest(ViewTab, { target: document.body, props });
  await until(() => document.querySelector('.tr[data-table="imports.direct"]:not(.th)') !== null);
}

const titles = (selector: string) => [...document.querySelectorAll<HTMLElement>(selector)].map((e) => e.title);

describe("a change of the language", () => {
  it("words_locks_and_where_imports_come_from", async () => {
    speak("English");
    const view = mfgView();
    await showOntology({ ...view, doc: { ...view.doc, editable: false } }, false);
    expect(titles(".lock")).toContain("Read-Only");
    const chips = () => [...document.querySelectorAll('.tr[data-table^="imports"] .chip')].map((e) => e.textContent);
    expect(chips()).toContain("Catalog");
    speak("German");
    expect(titles(".lock")).toContain("Schreibgeschützt");
    expect(titles(".lock")).not.toContain("Read-Only");
    expect(chips()).toContain("Katalog");
    expect(chips()).not.toContain("Catalog");
    expect(sourceName({ type: "Unresolved", catalog: null })).toBe("Nicht aufgelöst");
  });

  it("words_what_a_view_is_about", () => {
    speak("English");
    const heads = [arrangeEntity(machineView()).head, arrangeOntology(mfgView()).head];
    expect(heads.map((head) => head.kindLabel())).toEqual(["Class", "Ontology (Turtle)"]);
    speak("German");
    expect(heads.map((head) => head.kindLabel())).toEqual(["Klasse", "Ontologie (Turtle)"]);
  });

  it("words_why_a_field_was_refused", () => {
    speak("English");
    const { message } = fieldError(new NotTaken());
    speak("German");
    expect(worded(message)).toBe("Eingabe nicht übernommen");
  });

  it("numbers_of_lines_have_no_separators", async () => {
    speak("English");
    const view = machineView();
    for (const { rows } of view.sections.flatMap((s) => s.groups)) for (const row of rows) if (row.id.key === 187 || row.id.key === 140) row.stale = { line: 1234 };
    await showEntity(view);
    document.querySelector<HTMLButtonElement>('[data-key="s:usages"] .sec-t')?.click();
    await until(() => document.querySelector(".ur .warn") !== null);
    for (const language of ["English", "German"] as const) {
      speak(language);
      expect(document.querySelector(".stl")?.textContent).toContain("1234");
      expect(titles(".stl, .ur .warn").filter((title) => title.includes("1234"))).toHaveLength(2);
    }
    expect(ws?.fileName(1234)).toBe("Dokument 1234");
  });

  it("closes_an_open_context_menu", async () => {
    speak("English");
    await showEntity(machineView());
    document.querySelector('[data-row="r:3:86"]')?.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
    await until(() => document.querySelector(".menu-pop") !== null);
    speak("German");
    expect(document.querySelector(".menu-pop")).toBeNull();
  });

  it("words_an_open_menu_of_a_button", async () => {
    speak("English");
    const { ws: w } = workspace({}, { type: "ontology", doc: 3 });
    const group = w.editors.group(w.editors.focused);
    if (!group) throw new Error("no group");
    mountTest(TabBar, { target: document.body, props: { ws: w, group } });
    flushSync();
    document.querySelector<HTMLButtonElement>('[aria-label="Tab Actions"]')?.click();
    flushSync();
    expect(document.querySelector(".menu-pop")?.textContent).toContain(t("action-split-right"));
    speak("German");
    expect(document.querySelector(".menu-pop")?.textContent).toContain("Nach rechts teilen");
  });

  it("words_an_open_list_to_choose_from", async () => {
    speak("English");
    const view = mfgView();
    const [annotation] = view.header.annotations;
    const property = { type: "Entity", kind: "AnnotationProperty", iri: "urn:p", text: "p" } as const;
    const value = { text: "x", value_type: { type: "Plain" }, type_label: "", display: { markdown: false, blocks: [] } } as const;
    await showOntology({
      ...view,
      header: { ...view.header, annotations: [{ ...annotation, fields: [{ kind: "Annotation", text: "x" }], annotation: { property, value: { ...value, display: { markdown: false, blocks: [] } } } }] },
    });
    document.querySelector<HTMLButtonElement>('[data-row="r:3:5"] .tag')?.click();
    await until(() => document.querySelector(".seg") !== null);
    const names = () => [...document.querySelectorAll(".seg button")].map((e) => e.textContent);
    expect(names()).toEqual(["Language", "Datatype", "IRI", "None"]);
    speak("German");
    expect(names()).toEqual(["Sprache", "Datentyp", "IRI", "Ohne"]);
    expect(document.querySelector('[data-row="r:3:5"] .tag')?.textContent).toBe("Ohne");
    expect(titles('[data-row="r:3:5"] .tag')[0]).toMatch(/^Ohne/);
  });

  it("words_an_open_popup_to_move_rows", async () => {
    speak("English");
    await showEntity(machineView());
    document.querySelector<HTMLButtonElement>('[data-row="r:3:86"]')?.querySelector<HTMLButtonElement>("button.ont")?.click();
    await until(() => document.querySelector(".pick") !== null);
    expect(document.body.textContent).toContain(t("move-row-to"));
    expect(document.body.textContent).toContain(t("action-open-ontology"));
    speak("German");
    expect(document.body.textContent).toContain("Verschieben nach");
    expect(document.body.textContent).toContain("Ontologie öffnen");
  });

  it("words_why_a_file_or_an_input_was_not_taken", async () => {
    speak("English");
    const { ws: w, tab } = workspace({ read_file: () => Promise.reject(new Error("gone")) }, { type: "file", path: "/p/a.txt" });
    w.texts.open = async () => false;
    mountTest(TextEditor, { target: document.body, props: { ws: w, tab } });
    await until(() => document.querySelector(".error") !== null);
    expect(document.querySelector(".error")?.textContent).toBe("Cannot Open the File");
    const refused = new NotTaken();
    speak("German");
    expect(document.querySelector(".error")?.textContent).toBe("Die Datei lässt sich nicht öffnen");
    expect(worded(messageOf(refused))).toBe("Eingabe nicht übernommen");
  });

  it("words_drafts_and_locks_in_the_source", async () => {
    speak("English");
    let gone = false;
    const view = new EditorView({
      parent: document.body,
      state: EditorState.create({ doc: "abc", extensions: [drafts(() => [{ kind: "item", label: t("action-discard"), title: t("why-draft-gone"), disabled: gone, run: () => {} }])] }),
    });
    view.dispatch({ effects: addDrafts.of([{ at: 1, text: "", deleted: "x" }]) });
    const draft = () => [...document.querySelectorAll(".cm-draft-label, .cm-draft-action")].map((e) => e.textContent);
    expect(draft()).toEqual(["Deleted: x", "Discard"]);
    const button = document.querySelector<HTMLButtonElement>(".cm-draft-action");
    expect(button?.disabled).toBe(false);
    // The words say why it is disabled, so both change at once.
    gone = true;
    speak("German");
    expect(button?.disabled).toBe(true);
    expect(draft()).toEqual(["Gelöscht: x", "Verwerfen"]);
    expect(titles(".cm-draft-action")).toEqual(["Den Entwurf gibt es nicht mehr"]);
    // An editor that is gone is worded no more.
    const [label] = document.querySelectorAll(".cm-draft-label");
    view.destroy();
    speak("English");
    expect(label.textContent).toBe("Gelöscht: x");

    const source = { revision: 5, iri: "urn:a", text: "a", lines: [{ doc: 4, editable: false }], highlights: [], folds: [], documents: [] };
    const props = workspace({ view_entity_source: () => source }, { type: "entity", iri: "urn:a" });
    props.tab.mode = "source";
    mountTest(SourceEditor, { target: document.body, props });
    await until(() => document.querySelector(".cm-lock") !== null);
    expect(titles(".cm-lock")).toEqual(["Read-Only"]);
    speak("German");
    expect(titles(".cm-lock")).toEqual(["Schreibgeschützt"]);
    const lock = document.querySelector<HTMLElement>(".cm-lock");
    props.ws.sources.get(props.tab.id)?.destroy();
    speak("English");
    expect(lock?.title).toBe("Schreibgeschützt");
  });
});
