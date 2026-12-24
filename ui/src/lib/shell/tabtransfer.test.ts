// A tab moved to another window closes here only once it arrived there, and only if it is still the tab that left:
// the same tab, of the same project, with the text it took along. A drag to another window ends with the drag.

import { worded } from "../i18n/i18n.svelte";
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { flushSync } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { dragging } from "../drag/drag.svelte";
import EditorArea from "./EditorArea.svelte";
import { ProjectSession } from "./session.svelte";
import TabBar from "./TabBar.svelte";
import { Workspace } from "./workspace.svelte";
import { cleanUp, mountTest, until } from "../../test/helpers";

// jsdom has no Web Animations; tabs ask for theirs when they open.
if (typeof Element.prototype.getAnimations !== "function") Element.prototype.getAnimations = () => [];
const animate = Element.prototype.animate;

let ws: Workspace | null = null;
afterEach(() =>
  cleanUp({
    afterUnmount: () => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
      dragging.item = null;
      dragging.target = null;
      ws?.stop();
      ws?.notifications.clear();
      ws = null;
      vi.restoreAllMocks();
      Element.prototype.animate = animate;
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
  return { promise, resolve, reject };
}

function workspace(): Workspace {
  mockWindows("main");
  const w = new Workspace();
  ws = w;
  w.openTab({ type: "entity", iri: "http://e/a" }, "a", "Class");
  w.openTab({ type: "entity", iri: "http://e/b" }, "b", "Class");
  return w;
}

function pointer(type: string, x: number, y: number, id = 1) {
  const event = new MouseEvent(type, { button: 0, buttons: type === "pointerup" ? 0 : 1, bubbles: true, cancelable: true, clientX: x, clientY: y, screenX: x, screenY: y });
  Object.defineProperty(event, "pointerId", { value: id });
  return event;
}

/** „Move to New Window“ in the tab actions of `id`'s group. */
function moveToNewWindow(w: Workspace) {
  mountTest(TabBar, { target: document.body, props: { ws: w, group: w.editors.group("g1")! } });
  flushSync();
  document.querySelector<HTMLButtonElement>('[aria-label="Tab Actions"]')!.click();
  flushSync();
  [...document.querySelectorAll<HTMLButtonElement>(".menu-pop .mi")].find((b) => b.textContent?.includes("Move to New Window"))!.click();
}

describe("moving a tab to another window", () => {
  it("an_incoming_tab_cannot_replace_the_destination_draft", () => {
    mockIPC(() => null);
    const w = workspace();
    w.texts.seed("notes.md", { text: "destination draft", saved: "disk", hash: "h" });
    const opened = {
      target: { type: "file" as const, path: "notes.md" },
      unsaved: { text: "origin draft", saved: "disk", hash: "h" },
    };
    expect(w.received(opened)).toBe(false);
    expect(w.texts.get("notes.md")?.text).toBe("destination draft");
  });

  it("an_identical_incoming_draft_keeps_the_destinations_save_base", () => {
    mockIPC(() => null);
    const w = workspace();
    w.texts.seed("notes.md", { text: "shared draft", saved: "new disk", hash: "new" });
    const opened = {
      target: { type: "file" as const, path: "notes.md" },
      unsaved: { text: "shared draft", saved: "old disk", hash: "old" },
    };
    expect(w.received(opened)).toBe(true);
    expect(w.texts.unsavedOf("notes.md")).toEqual({ text: "shared draft", saved: "new disk", hash: "new" });
  });

  it("an_unchanged_unsaved_draft_is_reported_again_after_a_failed_notification", async () => {
    const called = vi.fn().mockRejectedValueOnce(new Error("unavailable")).mockResolvedValueOnce(null);
    mockIPC((cmd) => cmd === "set_unsaved_text" ? called() : null);
    const w = workspace();
    w.texts.seed("draft.md", { text: "draft", saved: "", hash: "h" });
    await expect(w.textsChanged()).rejects.toThrow("unavailable");
    await w.textsChanged();
    expect(called).toHaveBeenCalledTimes(2);
  });

  it("a_failed_reopen_read_cannot_remove_a_draft_adopted_during_the_read", async () => {
    const read = deferred<null>();
    let reading = false;
    mockIPC((cmd) => {
      if (cmd === "read_file") {
        reading = true;
        return read.promise;
      }
      return null;
    });
    const w = workspace();
    const file = "file:draft.md";
    w.openTab({ type: "file", path: "draft.md" });
    w.closeTab(file);
    expect(w.reopenClosed()).toBe(file);
    await until(() => reading);
    expect(w.received({
      target: { type: "file", path: "draft.md" },
      unsaved: { text: "adopted draft", saved: "", hash: "h" },
    })).toBe(true);
    read.reject(new Error("file missing"));
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(w.tab(file)).toBeDefined();
    expect(w.texts.get("draft.md")?.text).toBe("adopted draft");
  });

  it("a_tab_opened_again_while_its_old_one_moved_stays", async () => {
    const sent = deferred<null>();
    mockIPC((cmd) => (cmd === "open_editor_window" ? sent.promise : null));
    const w = workspace();
    moveToNewWindow(w);
    w.closeTab("iri:http://e/b", false);
    w.openTab({ type: "entity", iri: "http://e/b" }, "again", "Class");
    const again = w.tab("iri:http://e/b");
    sent.resolve(null);
    await new Promise((resolve) => setTimeout(resolve, 10));
    expect(w.tab("iri:http://e/b")).toBe(again);
  });

  it("a_failed_editor_start_releases_the_origin_with_its_draft", async () => {
    const sent = deferred<null>();
    mockIPC((cmd) => cmd === "open_editor_window" ? sent.promise : null);
    const w = workspace();
    const draft = { text: "latest", saved: "disk", hash: "h" };
    w.openTab({ type: "file", path: "notes.md" });
    w.texts.seed("notes.md", draft);
    moveToNewWindow(w);
    const held = document.body.hasAttribute("inert");
    sent.reject(new Error("startup timed out"));
    await until(() => w.notifications.list.length > 0);
    expect(w.tab("file:notes.md")).toBeDefined();
    expect(w.texts.unsavedOf("notes.md")).toEqual(draft);
    expect(document.body.hasAttribute("inert")).toBe(false);
    expect(held).toBe(true);
  });

  it("a_moved_tab_closes_once_it_arrived", async () => {
    const sent = deferred<null>();
    mockIPC((cmd) => (cmd === "open_editor_window" ? sent.promise : null));
    const w = workspace();
    moveToNewWindow(w);
    expect(w.tab("iri:http://e/b")).toBeDefined();
    sent.resolve(null);
    await until(() => w.tab("iri:http://e/b") === undefined);
  });

  it("a_text_changed_while_its_tab_moved_keeps_the_tab_and_says_so", async () => {
    const sent = deferred<null>();
    mockIPC((cmd) => {
      if (cmd === "open_editor_window") return sent.promise;
      if (cmd === "read_text") return { text: "old", hash: "h" };
      return null;
    });
    const w = workspace();
    w.openTab({ type: "file", path: "/p/notes.md" }, "notes.md", "File");
    w.texts.seed("/p/notes.md", { text: "typed", saved: "old", hash: "h" });
    moveToNewWindow(w);
    w.texts.edit("/p/notes.md", "typed more");
    sent.resolve(null);
    await until(() => w.notifications.list.length === 1);
    expect(w.tab("file:/p/notes.md")).toBeDefined();
    expect(w.texts.get("/p/notes.md")?.text).toBe("typed more");
    expect(worded(w.notifications.list[0].text)).toContain("notes.md");
  });

  it("a_text_saved_while_its_tab_moved_does_not_keep_the_tab", async () => {
    const sent = deferred<null>();
    mockIPC((cmd) => (cmd === "open_editor_window" ? sent.promise : null));
    const w = workspace();
    w.openTab({ type: "file", path: "/p/notes.md" }, "notes.md", "File");
    w.texts.seed("/p/notes.md", { text: "typed", saved: "old", hash: "h" });
    moveToNewWindow(w);
    // Saved meanwhile: the same text, no longer unsaved.
    w.texts.seed("/p/notes.md", { text: "typed", saved: "typed", hash: "h2" });
    sent.resolve(null);
    await until(() => w.tab("file:/p/notes.md") === undefined);
    expect(w.notifications.list).toEqual([]);
  });

  it("a_tab_whose_project_closed_while_it_moved_is_left_alone", async () => {
    const sent = deferred<null>();
    mockIPC((cmd) => (cmd === "open_editor_window" ? sent.promise : null));
    const w = workspace();
    moveToNewWindow(w);
    const old = w.session;
    w.session = new ProjectSession(w);
    old.end();
    w.openTab({ type: "entity", iri: "http://e/b" }, "b", "Class");
    sent.reject(new Error("gone"));
    await new Promise((resolve) => setTimeout(resolve, 10));
    expect(w.tab("iri:http://e/b")).toBeDefined();
    expect(w.notifications.list).toEqual([]);
  });
});

describe("dragging a tab to another window", () => {
  function area(w: Workspace) {
    mountTest(EditorArea, { target: document.body, props: { ws: w } });
    flushSync();
  }

  it("a_window_found_after_the_drag_ended_gets_no_preview", async () => {
    const lookup = deferred<string | null>();
    const previews: unknown[] = [];
    mockIPC(
      (cmd, args) => {
        if (cmd === "window_at") return lookup.promise;
        if (cmd === "drag_over") previews.push(args);
        return null;
      },
      { shouldMockEvents: true },
    );
    area(workspace());
    document.querySelector('[data-tab="iri:http://e/b"]')!.dispatchEvent(pointer("pointerdown", 10, 10));
    window.dispatchEvent(pointer("pointermove", -20, 10));
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    expect(dragging.active).toBe(false);
    lookup.resolve("editor-main-2");
    await new Promise((resolve) => setTimeout(resolve, 10));
    expect(previews).toEqual([]);
  });

  it("a_tab_whose_move_to_a_new_window_failed_opens_again_at_its_place", async () => {
    const animations: { reverse: ReturnType<typeof vi.fn>; cancel: ReturnType<typeof vi.fn>; onfinish: (() => void) | null; fill?: string }[] = [];
    Element.prototype.animate = function (_frames: unknown, options?: KeyframeAnimationOptions | number) {
      const animation = { reverse: vi.fn(), cancel: vi.fn(), onfinish: null, fill: typeof options === "object" ? options.fill : undefined };
      animations.push(animation);
      return animation as unknown as Animation;
    } as typeof Element.prototype.animate;
    mockIPC(
      (cmd) => {
        if (cmd === "window_at") return null;
        if (cmd === "open_editor_window") return Promise.reject(new Error("no window"));
        return null;
      },
      { shouldMockEvents: true },
    );
    const w = workspace();
    w.report = vi.fn();
    area(w);
    document.querySelector('[data-tab="iri:http://e/b"]')!.dispatchEvent(pointer("pointerdown", 10, 10));
    window.dispatchEvent(pointer("pointermove", -20, 10));
    window.dispatchEvent(pointer("pointerup", -20, 10));
    await until(() => vi.mocked(w.report).mock.calls.length === 1);
    // The tab collapsed when the drag began; it is still here, so it opens again.
    const collapse = animations.find((a) => a.fill === "forwards");
    expect(collapse).toBeDefined();
    expect(collapse!.reverse).toHaveBeenCalledOnce();
    expect(w.tab("iri:http://e/b")).toBeDefined();
  });
});
