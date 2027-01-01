// The names of entities wherever the window shows them: rows, popups, messages and menus take them from one place.

import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { flushSync } from "svelte";
import { afterEach, beforeEach, expect, it } from "vitest";
import { cleanUp, emitCore, mountTest, pressAt, stubClipboard, unmountTest, until } from "../../test/helpers";
import { fixesList, copyMessage } from "../actions/problem";
import type { AnnotationCell, ChangeRow, Diagnostic, EntityView, LiteralText, Row, TokenDto } from "../api/bindings";
import { entity, machineView, patchOf, row, withIds } from "../fixtures";
import { foreign, msg, worded } from "../i18n/i18n.svelte";
import { irisInText } from "../names.svelte";
import PopupBody from "../popup/PopupBody.svelte";
import ChangeShown from "../problems/ChangeShown.svelte";
import Message from "../problems/Message.svelte";
import ProblemArea from "../problems/ProblemArea.svelte";
import { problemsNow } from "../problems/quickfix";
import RichText from "../row/RichText.svelte";
import Balloons from "../shell/Balloons.svelte";
import DeleteEntities from "../shell/DeleteEntities.svelte";
import DeleteFiles from "../shell/DeleteFiles.svelte";
import { Workspace } from "../shell/workspace.svelte";
import ViewTab from "./ViewTab.svelte";

const NS = "https://w3id.org/acme/mfg#";
const [MACHINE, ASSET, CONTROLLER, CNC, LABEL] = [`${NS}Machine`, `${NS}Asset`, `${NS}Controller`, `${NS}CNCMachine`, `${NS}label`];
const PART = "http://purl.obolibrary.org/obo/BFO_0000178";

/** The names the core has, by IRI; an entity without one keeps its short form. */
let known: Record<string, string>;
let view: EntityView;
let asked: string[][];
let ws: Workspace;

beforeEach(() => {
  known = { [ASSET]: "asset", [PART]: "has continuant part", [CONTROLLER]: "controller unit", [CNC]: "CNC machine", [LABEL]: "name" };
  view = machineView();
  asked = [];
  mockIPC(
    (cmd, args) => {
      switch (cmd) {
        case "entity_names": {
          const { iris } = args as { iris: string[] };
          asked.push(iris);
          return { revision: 4, settled: true, names: iris.map((iri) => ({ text: known[iri] ?? `<${iri}>`, short: `<${iri}>`, shared: null, own: iri in known })) };
        }
        case "view_entity":
          return view;
        case "view_entity_patch":
          return patchOf(view, (args as { ids: Row["id"][] }).ids);
        case "undo_state":
          return { revision: view.revision, undo: null, redo: null, undo_len: 0, redo_len: 0 };
        default:
          return null;
      }
    },
    { shouldMockEvents: true },
  );
  mockWindows("main");
  ws = new Workspace();
  ws.listen();
  ws.project = { revision: 4, root: "/p", documents: [], current: 3, name: "p", has_settings: true };
  ws.current = 3;
});

afterEach(() => cleanUp({ afterUnmount: () => ws.stop() }));

const rowAt = (key: string) => document.querySelector<HTMLElement>(`[data-row="${key}"]`);
const axiom = (key: string) => rowAt(key)?.querySelector(".tokens")?.textContent;

/** Opens the tab of Machine; returns what the row `key` showed first. */
async function open(key = "r:3:86"): Promise<string | null | undefined> {
  ws.openTab({ type: "entity", iri: MACHINE });
  const tab = ws.tab(ws.active);
  if (!tab) throw new Error("no tab");
  let first: string | null | undefined;
  const watch = new MutationObserver(() => (first ??= axiom(key)));
  watch.observe(document.body, { childList: true, subtree: true, characterData: true });
  mountTest(ViewTab, { target: document.body, props: { ws, tab } });
  await until(() => axiom(key) !== undefined);
  watch.disconnect();
  return first ?? axiom(key);
}

/** `view` with an annotation of Machine by `property` as the row 90. */
function annotated(cell: AnnotationCell): EntityView {
  const tokens: TokenDto[] = [cell.property, { type: "Space", text: " " }, { type: "Literal", value: cell.value.text, lang: null, datatype: null, text: `"${cell.value.text}"` }];
  const made: Row = { ...row(90, tokens), annotation: cell, fields: [{ kind: "Annotation", text: cell.value.text }] };
  return withIds({
    ...view,
    sections: [{ id: "annotations", title: msg("section-annotations"), groups: [{ id: "annotations", title: msg("section-annotations"), add: null, rows: [made] }] }, ...view.sections],
  });
}

const words = (runs: Extract<LiteralText["blocks"][number], { type: "Paragraph" }>["runs"]): LiteralText => ({ markdown: true, blocks: [{ type: "Paragraph", gap: 0, runs }] });
const property: TokenDto = { type: "Entity", kind: "AnnotationProperty", iri: LABEL, text: ":label" };

it("an_axiom_shows_names_and_edits_its_short_names", async () => {
  // From the first moment: a name that came later would move the rows below.
  expect(await open("r:3:187")).toBe("has continuant part some controller unit");
  expect(rowAt("r:3:187")?.getAttribute("aria-label")).toBe("has continuant part some controller unit");
  const reference = rowAt("r:3:187")?.querySelector<HTMLElement>(".ref");
  expect([reference?.dataset.ref, axiom("r:3:86")]).toEqual([PART, "asset"]);
  const field = rowAt("r:3:187")?.querySelector<HTMLElement>(".axb .fb");
  if (!field) throw new Error("no field");
  field.dispatchEvent(new MouseEvent("dblclick", { bubbles: true, cancelable: true }));
  field.click();
  await until(() => document.querySelector('[contenteditable="plaintext-only"]') !== null);
  expect(document.querySelector('[contenteditable="plaintext-only"]')?.textContent).toBe("bfo:BFO_0000178 some Controller");
});

it("the_property_and_the_value_of_an_annotation_show_names", async () => {
  const value = { text: ASSET, value_type: { type: "Iri" as const }, type_label: "IRI", display: words([{ type: "Entity", kind: "Class", iri: ASSET, text: "Asset", own_text: false }]) };
  view = annotated({ property, value });
  ws.openTab({ type: "entity", iri: MACHINE });
  const tab = ws.tab(ws.active);
  if (!tab) throw new Error("no tab");
  mountTest(ViewTab, { target: document.body, props: { ws, tab } });
  await until(() => rowAt("r:3:90") !== null);
  expect(rowAt("r:3:90")?.querySelector(".pcell")?.textContent?.trim()).toBe("name");
  expect(rowAt("r:3:90")?.querySelector(".rt")?.textContent).toBe("asset");
  expect(rowAt("r:3:90")?.getAttribute("aria-label")).toBe(`name ${ASSET}`);
});

it("renaming_a_label_renames_it_in_rows_that_did_not_change", async () => {
  await open();
  const before = asked.length;
  known[ASSET] = "capital good";
  await emitCore("ModelChanged", {
    revision: 5, label: foreign("Edit"), changed_docs: [3], changed_iris: [ASSET, `${NS}Unshown`], headers: [], prefixes: [], texts: [], saved: [], current_ontology: false,
    current: null, documents_added: [], documents_removed: [], documents_moved: [], undo_forgotten: [], axioms: { added: [], removed: [], replaced: [{ doc: 3, key: 1 }] }, rerender: false, input: null,
  });
  await until(() => axiom("r:3:86") === "capital good");
  expect(asked.slice(before)).toEqual([[ASSET]]);
});

it("changing_the_rendering_renames_open_rows_popups_and_messages", async () => {
  await open();
  mountTest(PopupBody, {
    target: document.body,
    props: {
      tagClass: () => "",
      answer: {
        type: "entity",
        view: {
          revision: 4, partial: false, iri: MACHINE, name: "Machine", shown: view.shown, kinds: ["Class"], declared_in: null, editable: true, imported_from: null, deprecated: false,
          annotations: [{ id: { doc: 3, key: 90 }, editable: true, cell: { property, value: { text: "x", value_type: { type: "Plain" }, type_label: "", display: words([{ type: "Text", text: "x", bold: false, italic: false }]) } } }],
          axioms: [{ group: foreign("SubClass Of"), tokens: [entity("Asset", ASSET)] }], more_axioms: 0, usages: 1, namespace: NS, paths: [],
        },
      },
    },
  });
  mountTest(Message, { target: document.body, props: { text: msg("undo-delete", { name: { type: "Entity", value: ASSET } }) } });
  const shown = () => [axiom("r:3:86"), document.querySelector(".pop-lines .tokens")?.textContent, document.querySelector(".pop-lines .pk")?.textContent, document.querySelector(".msg .ref")?.textContent];
  await until(() => shown().join() === "asset,asset,name,asset");
  known = { [ASSET]: "Wirtschaftsgut", [LABEL]: "Bezeichnung" };
  await emitCore("NamesChanged", { revision: 4 });
  await until(() => shown().join() === "Wirtschaftsgut,Wirtschaftsgut,Bezeichnung,Wirtschaftsgut");
  // Without a name of its own an entity keeps the form it is written in.
  expect(axiom("r:3:187")).toBe("bfo:BFO_0000178 some Controller");
});

it("two_entities_with_one_label_are_told_apart_in_axioms", async () => {
  known = { [ASSET]: "State", [CONTROLLER]: "State", [PART]: "part" };
  await open();
  expect([axiom("r:3:86"), axiom("r:3:187")]).toEqual(["State", "part some State"]);
  // The index of all names is there now.
  known = { [ASSET]: "soma:State (State)", [CONTROLLER]: "dul:State (State)", [PART]: "part" };
  await emitCore("EntityIndexReady", { revision: 4 });
  await until(() => axiom("r:3:86") === "soma:State (State)");
  expect(axiom("r:3:187")).toBe("part some dul:State (State)");
});

it("a_markdown_link_keeps_the_words_of_its_author", async () => {
  const text = words([
    { type: "Entity", kind: "Class", iri: ASSET, text: "what we own", own_text: true },
    { type: "Text", text: " or ", bold: false, italic: false },
    { type: "Entity", kind: "Class", iri: ASSET, text: "<https://w3id.org/acme/mfg#Asset>", own_text: false },
  ]);
  expect([...irisInText(text)]).toEqual([ASSET]);
  mountTest(RichText, { target: document.body, props: { text } });
  await until(() => document.querySelector(".rt")?.textContent === "what we own or asset");
  expect([...document.querySelectorAll<HTMLElement>(".rt .ref")].map((ref) => ref.dataset.ref)).toEqual([ASSET, ASSET]);
});

const problem = (): Diagnostic => ({
  id: "d", rule: "r", severity: "Warning", message: msg("undo-delete", { name: { type: "Entity", value: ASSET } }),
  explanation: null, locations: [], related: [], suppressible: true,
  fixes: [{ key: "k", name: "f", title: msg("undo-delete", { name: { type: "Entity", value: CNC } }), kind: { type: "Change" }, asks: false }],
} as unknown as Diagnostic);

it("a_fix_title_in_the_menu_names_the_entity", async () => {
  const d = problem();
  await ws.session.names.load([ASSET, CNC]);
  const [entry] = fixesList.items?.({ ws, d }) ?? [];
  expect(entry.kind === "item" && entry.label).toContain("CNC machine");
  // What is copied is for elsewhere, where the name may mean nothing.
  const copied = stubClipboard();
  copyMessage.run?.({ ws, d });
  await until(() => copied.length === 1);
  expect(copied[0]).toContain(`<${ASSET}>`);
});

it("copying_a_row_gives_text_that_reads_back", async () => {
  const copied = stubClipboard();
  await open("r:3:187");
  const node = rowAt("r:3:187");
  node?.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true, ctrlKey: true }));
  node?.dispatchEvent(new MouseEvent("mouseup", { bubbles: true, cancelable: true, ctrlKey: true }));
  node?.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true, ctrlKey: true }));
  flushSync();
  pressAt(node, { key: "c", ctrlKey: true });
  await until(() => copied.length === 1);
  expect(copied[0]).toBe("bfo:BFO_0000178 some Controller");
});

it("what_a_change_marks_is_in_the_names_that_show", async () => {
  const line = (...tokens: TokenDto[]): ChangeRow => ({ tokens, depth: 0 });
  const space: TokenDto = { type: "Space", text: " " };
  const some: TokenDto = { type: "Keyword", text: "some" };
  const part = entity("bfo:BFO_0000178", PART);
  known[ASSET] = "goods";
  await ws.session.names.load([ASSET, CONTROLLER, PART]);
  mountTest(ChangeShown, {
    target: document.body,
    props: { preview: { removed: [line(part, space, some, space, entity("Asset", ASSET))], added: [line(part, space, some, space, entity("Controller", CONTROLLER))], other: [], warnings: [] } as never },
  });
  flushSync();
  expect([...document.querySelectorAll(".what")].map((line) => line.textContent)).toEqual(["has continuant part some goods", "has continuant part some controller unit"]);
  expect([...document.querySelectorAll(".what mark")].map((mark) => mark.textContent)).toEqual(["goods", "controller unit"]);
});

it("a_later_answer_names_nothing_in_the_next_project", async () => {
  await open();
  const before = ws.session.names;
  known[ASSET] = "old";
  before.renew();
  await emitCore("ModelChanged", {
    revision: 9, label: foreign("Close"), changed_docs: [], changed_iris: [], headers: [], prefixes: [], texts: [], saved: [], current_ontology: false, current: null,
    documents_added: [], documents_removed: [], documents_moved: [], undo_forgotten: [], axioms: { added: [], removed: [], replaced: [] }, rerender: false, input: null,
  });
  ws.session.end();
  await new Promise((resolve) => setTimeout(resolve, 20));
  expect(before.of(ASSET)?.text).toBe("asset");
});

const NAMED = { type: "Entity" as const, value: ASSET };
const deletion = msg("undo-delete", { name: NAMED });

/** The names come only once the test says so. */
function namesLater(answers: Record<string, unknown> = {}): () => void {
  let go!: () => void;
  const wait = new Promise<void>((resolve) => (go = resolve));
  mockIPC(async (cmd, args) => {
    if (cmd !== "entity_names") return answers[cmd] ?? null;
    await wait;
    return { revision: 4, settled: true, names: (args as { iris: string[] }).iris.map((iri) => ({ text: known[iri], short: iri, shared: null, own: true })) };
  }, { shouldMockEvents: true });
  return go;
}

const pause = () => new Promise((resolve) => setTimeout(resolve, 20));

it("problems_looked_up_for_a_menu_come_with_their_names", async () => {
  const problem = { id: "d1", rule: "r", severity: "Warning", locations: [], message: foreign("P"), detail: null, related: [], suppressible: true, fixes: [{ title: deletion, kind: { type: "Change", components: 1 }, key: "k", name: "k" }] };
  const go = namesLater({ diagnostics_by_id: [problem] });
  let title: string | undefined;
  const looked = problemsNow(ws, ["d1"]).then((found) => (title = worded(found![0].fixes[0].title)));
  await pause();
  expect(title).toBeUndefined();
  go();
  await looked;
  expect(title).toBe("Delete asset");
});

it("the_dialogs_for_deleting_show_names_from_the_start", async () => {
  const checks = [{ blocker: false, message: deletion }];
  const text = () => document.querySelector(".dlg-c")?.textContent ?? "";
  let go = namesLater({ preview_delete_entities: { revision: 4, removed: [], per_document: [], checks } });
  const first = mountTest(DeleteEntities, { target: document.body, props: { ws, iris: [MACHINE], names: ["Machine"], onclose: () => {} } });
  await pause();
  expect(text().trim()).toBe("…");
  go();
  await until(() => text().includes("Delete asset"));
  await unmountTest(first);
  ws.session.names.end();
  ws = new Workspace();
  ws.project = { revision: 4, root: "/p", documents: [], current: 3, name: "p", has_settings: true };
  go = namesLater({ preview_delete_files: { revision: 4, files: [{ path: "a.ttl", kind: "Ontology", notes: [deletion], details: [deletion] }], checks: [], trash: true, undoable: true, key: "k" } });
  mountTest(DeleteFiles, { target: document.body, props: { ws, paths: ["a.ttl"], onclose: () => {} } });
  await pause();
  expect(text().trim()).toBe("…");
  go();
  await until(() => text().includes("Delete asset"));
});

it("the_dialogs_for_deleting_do_not_wait_long_for_a_core_that_says_nothing", async () => {
  const checks = [{ blocker: false, message: deletion }];
  const text = () => document.querySelector(".dlg-c")?.textContent ?? "";
  const answers = {
    preview_delete_entities: { revision: 4, removed: [], per_document: [], checks },
    preview_delete_files: { revision: 4, files: [{ path: "a.ttl", kind: "Ontology", notes: [deletion], details: [] }], checks: [], trash: true, undoable: true, key: "k" },
  };
  namesLater(answers);
  const first = mountTest(DeleteEntities, { target: document.body, props: { ws, iris: [MACHINE], names: ["Machine"], onclose: () => {} } });
  await until(() => text().includes("Delete <"));
  await unmountTest(first);
  mountTest(DeleteFiles, { target: document.body, props: { ws, paths: ["a.ttl"], onclose: () => {} } });
  await until(() => text().includes("Delete <"));
});

it("a_problem_menu_and_its_popup_tell_long_iris_apart_and_a_notice_shows_them_whole", async () => {
  const long = (version: string) => `https://ontologies.example.org/manufacturing/machines-and-tools/releases/${version}`;
  const iris = ["2026-11-30", "2026-12-31"].map(long);
  const fix = (iri: string) => ({ title: msg("fix-replace-with", { entity: { type: "Entity" as const, value: iri } }), kind: { type: "Change" as const, components: 1 }, key: iri, name: iri });
  const d: Diagnostic = { id: "d1", rule: "r", severity: "Warning", locations: [], message: foreign("P"), detail: null, related: [], suppressible: true, fixes: iris.map(fix) };
  mockIPC((cmd, args) => {
    if (cmd === "diagnostics_by_id") return [d];
    if (cmd !== "entity_names") return null;
    return { revision: 4, settled: true, names: (args as { iris: string[] }).iris.map((text) => ({ text, short: text, shared: null, own: true })) };
  }, { shouldMockEvents: true });
  await ws.session.names.load(iris);
  const entries = fixesList.items!({ ws, d }).map((entry) => (entry.kind === "item" ? [entry.label, entry.title] : []));
  entries.forEach(([label, title], i) => {
    expect(label).toMatch(new RegExp(`^Replace with https:.*….*${iris[i].slice(-10)}$`));
    expect(title).toBe(`Replace with ${iris[i]}`);
  });
  mountTest(ProblemArea, { target: document.body, props: { ws, ids: ["d1"], revision: 4, asked: true } });
  await until(() => document.querySelectorAll(".fix").length === 2);
  const buttons = [...document.querySelectorAll<HTMLElement>(".fix")];
  expect(buttons.map((b) => [b.querySelector(".ft")?.textContent, b.title])).toEqual(entries);
  mountTest(Balloons, { target: document.body, props: { notifications: ws.notifications } });
  ws.notify({ kind: "info", text: d.fixes[1].title });
  flushSync();
  expect(document.querySelector(".balloon .text")?.textContent?.trim()).toBe(`Replace with ${iris[1]}`);
});

it("a_problem_menu_and_its_popup_name_an_entity_without_a_name_alike", async () => {
  const iris = [`${NS}Unnamed`, "https://ontologies.example.org/manufacturing/machines-and-tools/releases/2026-12-31"];
  const fix = (iri: string) => ({ title: msg("fix-replace-with", { entity: { type: "Entity" as const, value: iri } }), kind: { type: "Change" as const, components: 1 }, key: iri, name: iri });
  const d: Diagnostic = { id: "d1", rule: "r", severity: "Warning", locations: [], message: foreign("P"), detail: null, related: [], suppressible: true, fixes: iris.map(fix) };
  mockIPC((cmd, args) => {
    if (cmd === "diagnostics_by_id") return [d];
    if (cmd !== "entity_names") return null;
    return { revision: 4, settled: true, names: (args as { iris: string[] }).iris.map((iri) => ({ text: `<${iri}>`, short: `<${iri}>`, shared: null, own: false })) };
  }, { shouldMockEvents: true });
  await ws.session.names.load(iris);
  const entries = fixesList.items!({ ws, d }).map((entry) => (entry.kind === "item" ? [entry.label, entry.title ?? ""] : []));
  mountTest(ProblemArea, { target: document.body, props: { ws, ids: ["d1"], revision: 4, asked: true } });
  await until(() => document.querySelectorAll(".fix").length === 2);
  expect([...document.querySelectorAll<HTMLElement>(".fix")].map((b) => [b.querySelector(".ft")?.textContent, b.title])).toEqual(entries);
});

it("the_owners_of_a_usage_are_told_apart_in_their_menu", async () => {
  const iris = ["2026-11-30", "2026-12-31"].map((version) => `https://ontologies.example.org/manufacturing/machines-and-tools/releases/${version}`);
  for (const iri of iris) known[iri] = iri;
  view.sections[2].groups[0].rows[1].owners = iris.map((iri) => ({ type: "Entity", iri, kind: "Class", text: `<${iri}>` }));
  ws.openTab({ type: "entity", iri: MACHINE });
  const tab = ws.tab(ws.active);
  if (!tab) throw new Error("no tab");
  tab.folding.collapsed.delete("usages");
  mountTest(ViewTab, { target: document.body, props: { ws, tab } });
  await until(() => rowAt("r:3:140") !== null);
  document.querySelector<HTMLButtonElement>('[data-row="r:3:140"] .end .go')?.click();
  await until(() => document.querySelectorAll('[role="menuitem"]').length === 2);
  [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')].forEach((entry, i) => {
    expect(entry.textContent).toMatch(new RegExp(`https:.*….*${iris[i].slice(-10)}`));
    expect(entry.title, "the IRI is there once").toBe(iris[i]);
    expect(entry.getAttribute("aria-description")).toBe(iris[i]);
  });
});

it("a_notice_shows_once_its_names_are_there", async () => {
  const go = namesLater();
  mountTest(Balloons, { target: document.body, props: { notifications: ws.notifications } });
  const balloons = () => [...document.querySelectorAll(".balloon .text")].map((e) => e.textContent?.trim());
  ws.notify({ kind: "info", text: deletion });
  ws.notify({ kind: "info", text: foreign("Nothing to name") });
  await pause();
  expect(balloons()).toEqual(["Nothing to name"]);
  go();
  await until(() => balloons().length === 2);
  expect(balloons()).toContain("Delete asset");
  // Known by now: at once.
  ws.notify({ kind: "warning", text: deletion });
  flushSync();
  expect(balloons()).toHaveLength(3);
});

it("a_notice_does_not_wait_long_for_a_core_that_says_nothing", async () => {
  namesLater();
  ws.notify({ kind: "warning", text: deletion });
  expect(ws.notifications.balloons).toEqual([]);
  await until(() => ws.notifications.balloons.length === 1);
});
