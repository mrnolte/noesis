// The dialogs of a window answer the request they were opened for: a late answer neither closes a newer request
// nor reads what replaced it, and what it does to the project needs the project to be still open.

import { shownAt } from "../fixtures";
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { createRawSnippet, flushSync, tick } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import DeleteEntities from "./DeleteEntities.svelte";
import DeleteFiles from "./DeleteFiles.svelte";
import MoveAxioms from "./MoveAxioms.svelte";
import NewEntity from "./NewEntity.svelte";
import { ProjectSession } from "./session.svelte";
import ViewHost from "./ViewHost.svelte";
import { Workspace } from "./workspace.svelte";
import { cleanUp, mountTest, unmountTest, until } from "../../test/helpers";
import { foreign } from "../i18n/i18n.svelte";

let ws: Workspace | null = null;
afterEach(() =>
  cleanUp({
    afterUnmount: () => {
      ws?.stop();
      ws?.notifications.clear();
      ws = null;
    },
  }),
);

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((yes, no) => {
    resolve = yes;
    reject = no;
  });
  return { resolve, reject, promise };
}

function workspace(): Workspace {
  mockWindows("main");
  const w = new Workspace();
  ws = w;
  w.project = {
    root: "/p",
    name: "p",
    has_settings: false,
    revision: 4,
    current: 1,
    documents: [1, 2].map((id) => ({ id, path: shownAt(`/p/${id}.ttl`), key: `${id}.ttl`, name: `${id}`, format: "Turtle", keeps_text: true, origin: { type: "Project" as const } })),
  };
  w.current = 1;
  w.revision = 4;
  return w;
}

const filesPreview = (path: string) => ({ revision: 4, files: [{ path, kind: "Ontology", notes: [], details: [] }], checks: [], trash: true, undoable: true, key: "k" });
const entitiesPreview = { revision: 4, removed: [], read_only: [], checks: [] };
const primary = () => document.querySelector<HTMLButtonElement>(".dlg-f .pri")!;
const host = (w: Workspace) => mountTest(ViewHost, { target: document.body, props: { ws: w, children: createRawSnippet(() => ({ render: () => "<main></main>" })) } });

describe("dialogs and their requests", () => {
  it("enter_during_composition_does_not_confirm_deletion", async () => {
    const deleted = vi.fn();
    mockIPC((cmd) => {
      if (cmd === "preview_delete_files") return filesPreview("1.ttl");
      if (cmd === "delete_files") deleted();
      return null;
    });
    const w = workspace();
    host(w);
    w.dialog.replace({ type: "deleteFiles", value: ["1.ttl"] });
    flushSync();
    await until(() => !primary().disabled);
    // WebKit ends the composition before the key event and marks it by its code only.
    for (const composed of [{ isComposing: true }, { keyCode: 229 }]) {
      document.querySelector(".df")!.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, ...composed }));
      await tick();
    }
    expect(deleted).not.toHaveBeenCalled();
  });

  it("an_enter_and_a_click_share_one_delete_submission", async () => {
    const deleted = deferred<null>();
    const remove = vi.fn(() => deleted.promise);
    mockIPC((cmd) => {
      if (cmd === "preview_delete_files") return filesPreview("1.ttl");
      if (cmd === "delete_files") return remove();
      return null;
    });
    const w = workspace();
    host(w);
    w.dialog.replace({ type: "deleteFiles", value: ["1.ttl"] });
    flushSync();
    await until(() => !primary().disabled);
    const content = document.querySelector(".df")!;
    content.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    content.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", repeat: true, bubbles: true }));
    primary().click();
    await until(() => remove.mock.calls.length > 0);
    expect(remove).toHaveBeenCalledOnce();
    deleted.resolve(null);
  });

  it("opening_another_action_replaces_the_visible_dialog", async () => {
    mockIPC((cmd) => cmd === "preview_delete_files" ? filesPreview("1.ttl") : null);
    const w = workspace();
    host(w);
    w.dialog.replace({ type: "deleteFiles", value: ["1.ttl"] });
    flushSync();
    await until(() => !primary().disabled);
    w.dialog.replace({ type: "renameProject" });
    flushSync();
    expect([...document.querySelectorAll('[role="dialog"]')].map((dialog) => dialog.getAttribute("aria-label"))).toEqual(["Rename Project"]);
  });
  it("a_late_failure_of_a_replaced_delete_preview_leaves_the_new_request_open", async () => {
    const previews: { paths: string[]; reply: ReturnType<typeof deferred<ReturnType<typeof filesPreview>>> }[] = [];
    mockIPC((cmd, args) => {
      if (cmd !== "preview_delete_files") return null;
      const reply = deferred<ReturnType<typeof filesPreview>>();
      previews.push({ paths: (args as { paths: string[] }).paths, reply });
      return reply.promise;
    });
    const w = workspace();
    w.report = vi.fn();
    host(w);
    w.dialog.replace({ type: "deleteFiles", value: ["1.ttl"] });
    flushSync();
    await until(() => previews.length === 1);
    // Another „Delete…“ while the first is open: a dialog of its own, for its own files.
    w.dialog.replace({ type: "deleteFiles", value: ["2.ttl"] });
    flushSync();
    await until(() => previews.length === 2);
    expect(previews[1].paths).toEqual(["2.ttl"]);
    previews[0].reply.reject(new Error("old preview failure"));
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(w.dialog.find("deleteFiles")?.value).toEqual(["2.ttl"]);
    expect(w.report).not.toHaveBeenCalled();
    previews[1].reply.resolve(filesPreview("2.ttl"));
    await until(() => !primary().disabled);
    expect(document.querySelector(".dlg")?.getAttribute("aria-label")).toBe("Delete 2.ttl");
  });

  it("a_delete_goes_on_after_cancel_with_the_files_it_was_asked_for", async () => {
    const deleted = deferred<string>();
    const asked: string[][] = [];
    mockIPC((cmd, args) => {
      if (cmd === "preview_delete_files") return filesPreview("1.ttl");
      if (cmd === "delete_files") {
        asked.push((args as { paths: string[] }).paths);
        return deleted.promise;
      }
      return null;
    });
    const w = workspace();
    w.report = vi.fn();
    w.loadUndo = vi.fn();
    const request = w.dialog.replace({ type: "deleteFiles", value: ["1.ttl"] });
    const shown = mountTest(DeleteFiles, {
      target: document.body,
      props: {
        ws: w,
        // What the props are read from goes with Cancel.
        get paths() {
          if (w.dialog.current !== request) throw new Error("read after cancel");
          return request.value;
        },
        onclose: () => w.dialog.close(request),
      },
    });
    flushSync();
    await until(() => !primary().disabled);
    primary().click();
    await until(() => asked.length === 1);
    w.dialog.close(request);
    await unmountTest(shown);
    deleted.resolve("Delete 1.ttl");
    await until(() => vi.mocked(w.loadUndo).mock.calls.length === 1);
    expect(asked).toEqual([["1.ttl"]]);
    expect(w.report).not.toHaveBeenCalled();
  });

  it("a_delete_that_finishes_after_the_project_closed_changes_nothing_of_the_next", async () => {
    const deleted = deferred<string>();
    mockIPC((cmd) => {
      if (cmd === "preview_delete_files") return filesPreview("1.ttl");
      if (cmd === "delete_files") return deleted.promise;
      return null;
    });
    const w = workspace();
    w.report = vi.fn();
    w.loadUndo = vi.fn();
    mountTest(DeleteFiles, { target: document.body, props: { ws: w, paths: ["1.ttl"], onclose: () => {} } });
    flushSync();
    await until(() => !primary().disabled);
    primary().click();
    w.session.end();
    w.session = new ProjectSession(w);
    deleted.reject(new Error("failed"));
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(w.loadUndo).not.toHaveBeenCalled();
    expect(w.report).not.toHaveBeenCalled();
  });

  it("a_late_failure_of_a_replaced_entity_delete_preview_leaves_the_new_request_open", async () => {
    const previews: ReturnType<typeof deferred<typeof entitiesPreview>>[] = [];
    mockIPC((cmd) => {
      if (cmd !== "preview_delete_entities") return null;
      const reply = deferred<typeof entitiesPreview>();
      previews.push(reply);
      return reply.promise;
    });
    const w = workspace();
    w.report = vi.fn();
    host(w);
    w.dialog.replace({ type: "deleteEntities", value: { iris: ["http://e/A"], names: ["A"] } });
    flushSync();
    await until(() => previews.length === 1);
    w.dialog.replace({ type: "deleteEntities", value: { iris: ["http://e/B"], names: ["B"] } });
    flushSync();
    await until(() => previews.length === 2);
    previews[0].reject(new Error("old preview failure"));
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(w.dialog.find("deleteEntities")?.value).toEqual({ iris: ["http://e/B"], names: ["B"] });
    expect(w.report).not.toHaveBeenCalled();
    expect(document.querySelector(".dlg")?.getAttribute("aria-label")).toBe("Delete B");
  });

  it("an_entity_delete_that_finishes_after_cancel_forgets_the_entities_it_deleted", async () => {
    const deleted = deferred<unknown>();
    mockIPC((cmd) => {
      if (cmd === "preview_delete_entities") return entitiesPreview;
      if (cmd === "delete_entities") return deleted.promise;
      return null;
    });
    const w = workspace();
    w.report = vi.fn();
    w.forgetShown = vi.fn();
    const request = w.dialog.replace({ type: "deleteEntities", value: { iris: ["http://e/A"], names: ["A"] } });
    const shown = mountTest(DeleteEntities, {
      target: document.body,
      props: {
        ws: w,
        get iris() {
          if (w.dialog.current !== request) throw new Error("read after cancel");
          return request.value.iris;
        },
        names: ["A"],
        onclose: () => w.dialog.close(request),
      },
    });
    flushSync();
    await until(() => !primary().disabled);
    primary().click();
    w.dialog.close(request);
    await unmountTest(shown);
    deleted.resolve({ revision: 5, label: foreign("Delete A"), effect: true, created: [], renamed: [] });
    await until(() => vi.mocked(w.forgetShown).mock.calls.length === 1);
    const forgets = vi.mocked(w.forgetShown).mock.calls[0][0];
    expect(forgets({ type: "entity", iri: "http://e/A" })).toBe(true);
    expect(w.report).not.toHaveBeenCalled();
  });

  it("a_closed_new_file_dialog_ignores_a_late_preview_error", async () => {
    const preview = deferred<never>();
    const check = vi.fn(() => preview.promise);
    mockIPC((cmd) => cmd === "preview_new_file" ? check() : null);
    const w = workspace();
    w.report = vi.fn();
    host(w);
    const request = w.dialog.replace({ type: "newFile", value: { kind: "Text", folder: "" } });
    flushSync();
    await until(() => check.mock.calls.length === 1);
    w.dialog.close(request);
    flushSync();
    expect(document.querySelector(".nf")).toBeNull();
    const failure = new Error("late file preview");
    preview.reject(failure);
    // Let the rejection pass through the bindings and the preview handler.
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(w.report).not.toHaveBeenCalledWith(failure);
  });

  it("a_late_close_of_a_replaced_new_file_dialog_leaves_the_new_request_open", async () => {
    const made = deferred<unknown>();
    const create = vi.fn(() => made.promise);
    mockIPC((cmd) => {
      if (cmd === "preview_new_file") return { path: "notes.txt", suggested_iri: null, checks: [], key: "k" };
      return cmd === "new_file" ? create() : null;
    });
    const w = workspace();
    const undo = vi.spyOn(w, "loadUndo");
    host(w);
    w.dialog.replace({ type: "newFile", value: { kind: "Text", folder: "" } });
    flushSync();
    await until(() => document.querySelector(".dlg") !== null && !primary().disabled);
    primary().click();
    await until(() => create.mock.calls.length === 1);
    const first = document.querySelector<HTMLElement>(".dlg");
    const second = w.dialog.replace({ type: "newFile", value: { kind: "Text", folder: "docs" } });
    flushSync();
    // A dialog of its own, not the old one with new props.
    expect(document.querySelector(".dlg")).not.toBe(first);
    expect(first?.isConnected).toBe(false);
    // The first one is done now and closes what it was opened for only.
    made.resolve({ path: "notes.txt", doc: null, label: "New File notes.txt" });
    await until(() => undo.mock.calls.length > 0);
    await tick();
    expect(w.dialog.current).toBe(second);
    expect(document.querySelector(".dlg")).not.toBeNull();
  });

  it("creating_a_file_does_not_open_it_in_the_next_project_after_refreshing_undo", async () => {
    const undo = deferred<null>();
    const refresh = vi.fn(() => undo.promise);
    mockIPC((cmd) => {
      if (cmd === "preview_new_file") return { path: "notes.txt", suggested_iri: null, checks: [], key: "k" };
      if (cmd === "new_file") return { path: "notes.txt", doc: 1, label: "New File" };
      if (cmd === "undo_state") return refresh();
      return null;
    });
    const w = workspace();
    host(w);
    w.dialog.replace({ type: "newFile", value: { kind: "Text", folder: "" } });
    flushSync();
    const name = document.querySelector<HTMLInputElement>('[aria-label="Name"]')!;
    name.value = "notes.txt";
    name.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    await until(() => !primary().disabled);
    primary().click();
    await until(() => refresh.mock.calls.length > 0);
    const old = w.session;
    w.session = new ProjectSession(w);
    old.end();
    undo.resolve(null);
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(w.tabs).toEqual([]);
  });

  it("an_entity_created_after_the_project_closed_opens_no_tab_in_the_next", async () => {
    const made = deferred<unknown>();
    mockIPC((cmd) => {
      if (cmd === "preview_new_entity") return { revision: 4, doc: 1, generated: "http://e/A", generated_shown: "e:A", iri: "http://e/A", axioms: [], checks: [], key: "k" };
      if (cmd === "new_entity") return made.promise;
      return null;
    });
    const w = workspace();
    mountTest(NewEntity, { target: document.body, props: { ws: w, context: { type: "kind", kind: "Class" }, onclose: () => {} } });
    flushSync();
    const name = document.querySelector<HTMLInputElement>('[aria-label="Name"]')!;
    name.value = "A";
    name.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    await until(() => !primary().disabled);
    primary().click();
    w.session.end();
    w.session = new ProjectSession(w);
    made.resolve({ applied: { revision: 5, label: foreign("New"), effect: true, created: [], renamed: [] }, iri: "http://e/A" });
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(w.tabs).toEqual([]);
  });

  it("a_move_that_fails_after_the_project_closed_reports_nothing", async () => {
    const moved = deferred<unknown>();
    mockIPC((cmd) => {
      if (cmd === "preview_move") return { revision: 4, moved: [{ doc: 1, key: 7 }], removed: [], unchanged: [], axioms: [], imports: [], checks: [] };
      if (cmd === "move_axioms") return moved.promise;
      return null;
    });
    const w = workspace();
    w.report = vi.fn();
    mountTest(MoveAxioms, { target: document.body, props: { ws: w, ids: [{ doc: 1, key: 7 }], to: 2, onclose: () => {} } });
    flushSync();
    await until(() => !primary().disabled);
    primary().click();
    w.session.end();
    w.session = new ProjectSession(w);
    moved.reject(new Error("gone"));
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(w.report).not.toHaveBeenCalled();
  });
});
