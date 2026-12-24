// Tabs of ontologies whose files another program deleted.
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { tick } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import { cleanUp, emitCore, mountTest, until } from "../../test/helpers";
import type { DocRef, ModelChanged, ProjectInfo } from "../api/bindings";
import { shownAt } from "../fixtures";
import SaveDialogs from "./SaveDialogs.svelte";
import { Workspace } from "./workspace.svelte";

let ws: Workspace | null = null;

afterEach(() => cleanUp({
  afterUnmount: () => {
    ws?.stop();
    ws = null;
  },
}));

function change(revision: number, parts: Partial<ModelChanged>): ModelChanged {
  return {
    revision,
    label: "External Change",
    changed_docs: [],
    changed_iris: [],
    headers: [],
    prefixes: [],
    texts: [],
    saved: [],
    current_ontology: false,
    current: null,
    documents_added: [],
    documents_removed: [],
    documents_moved: [],
    undo_forgotten: [],
    axioms: { added: [], removed: [], replaced: [] },
    rerender: false,
    input: null,
    ...parts,
  };
}

/** The core and the app as far as these tabs ask them. */
class Host {
  /** The documents whose files are gone. */
  gone = new Set<number>();
  readOnly = new Set<number>();
  /** The documents that left the project. */
  left = new Set<number>();
  /** Whether another window shows whatever is asked about. */
  elsewhere = false;
  saves = true;
  shown: number[][] = [];
  calls: [string, unknown][] = [];

  ref(id: number): DocRef {
    const gone = this.gone.has(id);
    const editable = !this.readOnly.has(id);
    return { id, name: `o${id}`, path: shownAt(`/a/o${id}.ttl`), editable, dirty: gone && editable, gone };
  }

  answer(cmd: string, args: unknown): unknown {
    switch (cmd) {
      case "project_info":
        return { ...project(), revision: 7, documents: project().documents.filter((doc) => !this.left.has(doc.id)) };
      case "view_document":
        return { revision: 5, doc: this.ref((args as { doc: number }).doc), ontology_iri: null, version_iri: null, format: "Turtle", components: 1 };
      case "set_shown_documents":
        this.shown.push((args as { docs: number[] }).docs);
        return null;
      case "document_shown_elsewhere":
        return this.elsewhere;
      case "save": {
        this.calls.push([cmd, args]);
        const docs = (args as { docs: number[] }).docs;
        if (this.saves) for (const doc of docs) this.gone.delete(doc);
        return { revision: 5, saved: [], failed: this.saves ? [] : docs.map((doc) => ({ doc, code: "Io", message: "no folder", disk: null })) };
      }
      case "reload_documents":
        this.calls.push([cmd, args]);
        return { revision: 6, externally_changed: [] };
      default:
        return null;
    }
  }
}

function project(): ProjectInfo {
  return {
    revision: 4,
    root: "/a",
    documents: [0, 1, 2].map((id) => ({ id, path: shownAt(`/a/o${id}.ttl`), key: `o${id}.ttl`, name: "", format: "Turtle", origin: { type: "Project" } })),
    current: 0,
    name: "a",
    has_settings: true,
  };
}

/** A window with the tabs of the documents 0 and 1, then the file of 1 deleted by another program. */
async function deletedElsewhere(host: Host): Promise<Workspace> {
  mockIPC((cmd, args) => host.answer(cmd, args), { shouldMockEvents: true });
  mockWindows("main");
  const w = (ws = new Workspace());
  w.project = project();
  w.know([0, 1, 2].map((id) => host.ref(id)));
  w.openTab({ type: "ontology", doc: 0 });
  w.openTab({ type: "ontology", doc: 1 });
  await w.listen();
  host.gone.add(1);
  await emitCore("ModelChanged", change(5, { documents_moved: [1] }));
  await until(() => w.tab("doc:1")?.gone === true);
  return w;
}

const buttons = () => [...document.querySelectorAll("button")].map((b) => b.textContent?.trim());

describe("tabs of deleted ontologies", () => {
  it("the_tab_stays_marked_until_the_file_is_there_again", async () => {
    const host = new Host();
    const w = await deletedElsewhere(host);
    expect(w.tab("doc:1")).toMatchObject({ gone: true, dirty: true });
    expect(w.tab("doc:0")?.gone).toBe(false);
    // Another tab of it is marked too.
    const copy = w.duplicateSplit("doc:1", "right");
    expect(w.tab(copy)?.gone).toBe(true);
    host.gone.delete(1);
    await emitCore("ModelChanged", change(6, { documents_moved: [1] }));
    await until(() => w.tab("doc:1")?.gone === false);
    expect(w.tab("doc:1")?.dirty).toBe(false);
    expect(w.tab(copy)?.gone).toBe(false);
  });

  it("one_that_leaves_right_after_its_file_is_not_named_as_changed", async () => {
    const host = new Host();
    const w = await deletedElsewhere(host);
    // Its last tab closed as the file went: marked first, it has left by the time the project is asked for.
    host.left.add(1);
    await emitCore("ModelChanged", change(6, { documents_moved: [1] }));
    await until(() => !w.infos().some((doc) => doc.id === 1));
    await tick();
    expect(w.notice).toBeNull();
  });

  it("the_app_hears_which_ontologies_the_tabs_show", async () => {
    const host = new Host();
    const w = await deletedElsewhere(host);
    await until(() => host.shown.length === 1);
    expect(host.shown).toEqual([[0, 1]]);
    w.openTab({ type: "entity", iri: "http://example.org/A" });
    w.openTab({ type: "ontology", doc: 2 });
    await until(() => host.shown.length === 2);
    w.closeTab("doc:0");
    await until(() => host.shown.length === 3);
    expect(host.shown.slice(1)).toEqual([[0, 1, 2], [1, 2]]);
  });

  it("closing_its_last_tab_asks_and_saving_creates_the_file", async () => {
    const host = new Host();
    const w = await deletedElsewhere(host);
    const copy = w.duplicateSplit("doc:1", "right") ?? "";
    w.closeTab(copy);
    await tick();
    expect(w.tab(copy)).toBeUndefined();
    expect(w.saving.dialog).toBeNull();
    w.closeTab("doc:1");
    await until(() => w.saving.dialog !== null);
    expect(w.saving.dialog).toMatchObject({ type: "closeText", path: "/a/o1.ttl", doc: 1 });
    // Not saved: the tab stays.
    host.saves = false;
    await w.saving.answerCloseText(true);
    expect(w.tab("doc:1")).toBeDefined();
    w.saving.dismiss();
    host.saves = true;
    w.closeTab("doc:1");
    await until(() => w.saving.dialog !== null);
    await w.saving.answerCloseText(true);
    expect(w.tab("doc:1")).toBeUndefined();
    expect(host.calls.map(([cmd]) => cmd)).toEqual(["save", "save"]);
  });

  it("closed_without_saving_the_ontology_goes", async () => {
    const host = new Host();
    const w = await deletedElsewhere(host);
    w.closeTab("doc:1");
    await until(() => w.saving.dialog !== null);
    w.saving.dismiss();
    expect(w.tab("doc:1")).toBeDefined();
    w.closeTab("doc:1");
    await until(() => w.saving.dialog !== null);
    await w.saving.answerCloseText(false);
    await until(() => w.tab("doc:1") === undefined);
    expect(host.calls).toEqual([["reload_documents", { docs: [1], discardUnsaved: true }]]);
  });

  it("dont_save_keeps_what_came_while_the_question_waited", async () => {
    const host = new Host();
    const w = await deletedElsewhere(host);
    // Another window changed it: the answer was not about that.
    w.closeTab("doc:1");
    await until(() => w.saving.dialog !== null);
    let heard = false;
    w.subscribe(() => (heard = true));
    await emitCore("ModelChanged", change(8, { label: "Edit", changed_docs: [1] }));
    await until(() => heard);
    await w.saving.answerCloseText(false);
    expect(w.tab("doc:1")).toBeDefined();
    // Another window shows it by now: only the tab goes.
    w.closeTab("doc:1");
    await until(() => w.saving.dialog !== null);
    host.elsewhere = true;
    await w.saving.answerCloseText(false);
    await until(() => w.tab("doc:1") === undefined);
    expect(host.calls).toEqual([]);
  });

  it("while_another_window_shows_it_a_tab_closes_without_a_question", async () => {
    const host = new Host();
    host.elsewhere = true;
    const w = await deletedElsewhere(host);
    w.closeTab("doc:1");
    await until(() => w.tab("doc:1") === undefined);
    expect(w.saving.dialog).toBeNull();
    expect(host.calls).toEqual([]);
  });

  it("closing_all_tabs_asks_about_the_deleted_one_only", async () => {
    const host = new Host();
    const w = await deletedElsewhere(host);
    w.closeTabs(["doc:0", "doc:1"]);
    await until(() => w.saving.dialog !== null);
    expect(w.saving.dialog).toMatchObject({ type: "closeText", doc: 1 });
    expect(w.tabs.map((tab) => tab.id)).toEqual(["doc:1"]);
  });

  it("one_that_left_the_preview_gets_a_tab_of_its_own", async () => {
    const host = new Host();
    const w = await deletedElsewhere(host);
    w.closeTab("doc:0");
    host.elsewhere = true;
    w.closeTab("doc:1");
    await until(() => w.tabs.length === 0);
    w.select({ type: "ontology", doc: 1 });
    w.openPreview();
    w.select({ type: "ontology", doc: 0 });
    expect(w.previewTab?.target).toEqual({ type: "ontology", doc: 0 });
    expect(w.active).toBe(w.previewTab?.id);
    expect(w.tab("doc:1")).toMatchObject({ gone: true, preview: false });
  });

  it("a_read_only_one_is_not_offered_to_save", async () => {
    const host = new Host();
    host.readOnly.add(1);
    const w = await deletedElsewhere(host);
    mountTest(SaveDialogs, { target: document.body, props: { ws: w } });
    w.closeTab("doc:1");
    await until(() => buttons().includes("Close"));
    expect(document.body.textContent).toContain("o1.ttl Deleted on Disk");
    expect(buttons()).not.toContain("Save");
    host.readOnly.clear();
    w.know([host.ref(1)]);
    await tick();
    expect(buttons()).toEqual(expect.arrayContaining(["Cancel", "Don't Save", "Save"]));
  });
});
