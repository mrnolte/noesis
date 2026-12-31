import { shownAt } from "../fixtures";
import { emit } from "@tauri-apps/api/event";
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { flushSync, tick } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import { ChangeSet } from "@codemirror/state";
import { commands, type InputResult, type ProjectInfo, type SaveErrorDto, type SaveReport, type WindowPart } from "../api/bindings";
import App from "../../App.svelte";
import { InputQueue } from "../source/input";
import SaveDialogs from "./SaveDialogs.svelte";
import { Workspace } from "./workspace.svelte";
import { cleanUp, emitCore, mountTest, noticeText, textOf, until } from "../../test/helpers";
import { foreign, worded } from "../i18n/i18n.svelte";

let ws: Workspace | null = null;

afterEach(() => cleanUp({ afterUnmount: () => {
  ws?.stop();
  ws = null;
} }));

function project(): ProjectInfo {
  return {
    revision: 4,
    root: "/p",
    name: "p",
    has_settings: true,
    documents: [
      { id: 1, path: shownAt("/p/a.ttl"), key: "a.ttl", name: "", format: "Turtle", keeps_text: true, origin: { type: "Project" } },
      { id: 2, path: shownAt("/p/o.ofn"), key: "o.ofn", name: "", format: "Functional Syntax", keeps_text: true, origin: { type: "Project" } },
    ],
    current: 1,
  };
}

function report(failed: SaveErrorDto[], saved: number[] = []): SaveReport {
  return { revision: 5, saved, failed };
}

function failure(doc: number, code: SaveErrorDto["code"]): SaveErrorDto {
  const disk = code === "ExternallyChanged" ? { hash: `h${doc}` } : code === "ExternallyDeleted" ? { hash: null } : null;
  return { doc, path: doc === 1 ? "/p/a.ttl" : "/p/o.ofn", code, message: foreign(`${code}`), disk };
}

/** A workspace with the project `/p` and the save dialogs mounted. */
function opened(): Workspace {
  const w = new Workspace();
  w.project = project();
  w.revision = 4;
  mountTest(SaveDialogs, { target: document.body, props: { ws: w } });
  flushSync();
  ws = w;
  return w;
}

function button(label: string): HTMLButtonElement {
  const found = [...document.querySelectorAll("button")].find((b) => b.textContent?.trim() === label);
  if (!found) throw new Error(`no button ${label}: ${document.body.textContent}`);
  return found;
}

function title(): string | null {
  return document.querySelector('[role="dialog"]')?.getAttribute("aria-label") ?? null;
}

describe("saving", () => {
  it("ctrl_s_saves_all", async () => {
    const calls: [string, unknown][] = [];
    mockIPC(
      (cmd, args) => {
        calls.push([cmd, args]);
        switch (cmd) {
          case "startup":
            return { path: "/p", data_view_bench: false };
          case "open_project":
            return project();
          case "undo_state":
            return { revision: 4, undo: null, redo: null, undo_len: 0, redo_len: 0 };
          case "save_all":
            return report([], [1]);
          default:
            return null;
        }
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    mountTest(App, { target: document.body });
    await until(() => calls.some(([cmd]) => cmd === "open_project"));
    await tick();
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "s", code: "KeyS", ctrlKey: true }));
    await until(() => calls.some(([cmd]) => cmd === "save_all"));
    expect(calls.find(([cmd]) => cmd === "save_all")?.[1]).toEqual({ request: { allowRewrite: false } });
  });

  it("save_sends_input_typed_just_before", async () => {
    const calls: string[] = [];
    mockIPC((cmd) => {
      calls.push(cmd);
      return cmd === "save_all" ? report([], [1]) : null;
    });
    const w = opened();
    const send = async (): Promise<InputResult> => {
      calls.push("input_text");
      return { diagnostics: [], seq: 1, version: 6, applied: true, resync: null, joined: [], drafts: [], message: null };
    };
    const queue = new InputQueue(1, 1, 4, send, () => false);
    w.inputs.add(queue);
    // Typed, and saved before the pause of 150 ms is over.
    queue.push(ChangeSet.of({ from: 3, insert: "d" }, 3), textOf(3));
    expect(await w.saving.saveAll()).toBe(true);
    expect(calls).toEqual(["input_text", "save_all"]);
  });

  it("a_save_waiting_for_input_stops_when_its_session_ends", async () => {
    const calls: string[] = [];
    mockIPC((cmd) => {
      calls.push(cmd);
      return cmd === "save" ? report([], [1]) : null;
    });
    const w = opened();
    let answer!: () => void;
    const queue = new InputQueue(1, 1, 4, () => new Promise<InputResult>((resolve) => {
      answer = () => resolve({ diagnostics: [], seq: 1, version: 5, applied: true, resync: null, joined: [], drafts: [], message: null });
    }), () => false);
    w.inputs.add(queue);
    queue.push(ChangeSet.of({ from: 3, insert: "d" }, 3), textOf(3));
    const saving = w.saving.save([1], true);
    await until(() => answer !== undefined);
    w.session.end();
    answer();
    const saved = await saving;
    expect(calls).not.toContain("save");
    expect(saved).toBe(false);
  });

  it("save_all_fails_with_draft_left", async () => {
    // The core resynced the editor: its input stays as a draft, which no save writes.
    const calls: string[] = [];
    mockIPC((cmd) => {
      calls.push(cmd);
      return cmd === "save_all" ? report([], [1]) : null;
    });
    const w = opened();
    const queue = new InputQueue(1, 1, 4, async () => {
      throw new Error("nothing goes out");
    }, () => false);
    w.inputs.add(queue);
    queue.setDrafts(1);
    expect(await w.saving.saveAll()).toBe(false);
    expect(calls).toContain("save_all");
    expect(calls).not.toContain("input_text");
  });

  /** A queue of document 1 whose input the core refuses, with "d" typed. */
  function refusedInput(w: Workspace): InputQueue {
    const refuse = async (): Promise<InputResult> => ({ diagnostics: [], seq: 1, version: 4, applied: false, resync: null, joined: [], drafts: [], message: foreign("Unknown class") });
    const queue = new InputQueue(1, 1, 4, refuse, () => false);
    w.inputs.add(queue);
    queue.push(ChangeSet.of({ from: 3, insert: "d" }, 3), textOf(3));
    return queue;
  }

  it("save_all_rechecks_drafts_after_the_last_text_write", async () => {
    const w = opened();
    let finish!: (hash: string) => void;
    const writing = new Promise<string>((resolve) => { finish = resolve; });
    let documentsSaved = false;
    mockIPC((cmd) => {
      if (cmd === "write_file") return writing;
      if (cmd !== "save_all") return null;
      documentsSaved = true;
      return report([], [1]);
    });
    w.texts.seed("a", { text: "one", saved: "zero", hash: "h0" });
    const saving = w.saving.saveAll();
    await until(() => documentsSaved);
    await tick();
    const input = new InputQueue(1, 1, 4, async () => { throw new Error("unexpected input"); }, () => false);
    input.setDrafts(1);
    w.inputs.add(input);
    finish("h1");
    expect(await saving).toBe(false);
    expect(noticeText(w)).toBe("Input Not Taken Is Not Saved: a.ttl");
  });

  it("save_all_reports_a_new_draft_created_while_writing", async () => {
    const w = opened();
    mockIPC((cmd) => {
      if (cmd !== "save_all") return null;
      const queue = new InputQueue(1, 1, 4, async () => { throw new Error("unexpected input"); }, () => false);
      queue.setDrafts(1);
      w.inputs.add(queue);
      return report([], [1]);
    });
    expect(await w.saving.saveAll()).toBe(false);
    expect(noticeText(w)).toBe("Input Not Taken Is Not Saved: a.ttl");
  });

  it("saving_says_that_typed_text_the_core_did_not_take_is_not_written", async () => {
    const calls: string[] = [];
    mockIPC((cmd) => {
      calls.push(cmd);
      return cmd === "save_all" || cmd === "save" ? report([], [1]) : null;
    });
    const w = opened();
    const queue = refusedInput(w);
    expect(await w.saving.saveAll()).toBe(false);
    // The rest is saved; the typed text stays the editor's.
    expect(calls).toContain("save_all");
    expect(noticeText(w)).toBe("Input Not Taken Is Not Saved: a.ttl");
    expect(queue.holdsUntaken()).toBe(true);
    // Saving another document does not count it.
    expect(await w.saving.save([2])).toBe(true);
  });

  it("closing_asks_about_typed_text_the_core_did_not_take", async () => {
    const unsaved: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd === "set_unsaved_text") unsaved.push((args as { files: string[] }).files);
      return null;
    });
    const w = opened();
    const queue = refusedInput(w);
    await queue.settle().catch(() => {});
    w.textsChanged();
    // The app asks before the window or the project closes, as for unsaved text.
    await until(() => unsaved.length === 1);
    expect(unsaved).toEqual([["/p/a.ttl"]]);
    w.saving.closeRequested({ attempt: 1, unsaved: [], lost: [], texts: [], ask: true });
    flushSync();
    expect(title()).toBe("p Has Unsaved Changes");
    expect(document.body.textContent).toContain("a.ttl");
  });

  it("closing_a_source_tab_with_text_not_taken_asks_first", async () => {
    mockIPC(() => null);
    const w = opened();
    const queue = refusedInput(w);
    await queue.settle().catch(() => {});
    w.openTab({ type: "ontology", doc: 1 }, "a", "Ontology");
    const tab = w.tabs[0].id;
    w.sourceInputs.set(tab, queue);
    w.closeTab(tab);
    flushSync();
    expect(title()).toBe("Close a.ttl With Input Not Taken?");
    button("Cancel").click();
    flushSync();
    expect(w.tabs.map((t) => t.id)).toEqual([tab]);
    w.closeTab(tab);
    flushSync();
    button("Close and Discard").click();
    flushSync();
    expect(w.tabs).toEqual([]);
  });

  it("closing_several_tabs_with_text_not_taken_asks_once_and_closes_the_rest", async () => {
    mockIPC(() => null);
    const w = opened();
    const held = refusedInput(w);
    await held.settle().catch(() => {});
    const other = new InputQueue(2, 1, 4, async () => ({ diagnostics: [], seq: 1, version: 4, applied: false, resync: null, joined: [], drafts: [], message: foreign("No") }), () => false);
    other.push(ChangeSet.of({ from: 0, insert: "x" }, 3), textOf(3));
    await other.settle().catch(() => {});
    w.openTab({ type: "ontology", doc: 1 }, "a", "Ontology");
    w.openTab({ type: "ontology", doc: 2 }, "o", "Ontology");
    w.openTab({ type: "file", path: "notes.md" }, "notes.md", "File");
    const [a, o, notes] = w.tabs.map((t) => t.id);
    w.sourceInputs.set(a, held);
    w.sourceInputs.set(o, other);
    w.closeTabs([a, o, notes]);
    flushSync();
    // One question for both; the tab without such text is closed already.
    expect(title()).toBe("Close 2 Files With Input Not Taken?");
    expect(w.tabs.map((t) => t.id)).toEqual([a, o]);
    button("Close and Discard").click();
    flushSync();
    expect(w.tabs).toEqual([]);
    expect(w.saving.dialog).toBeNull();
  });

  it("a_deleted_document_closes_its_tab_without_asking_about_text_not_taken", async () => {
    mockIPC(() => null);
    const w = opened();
    const queue = refusedInput(w);
    await queue.settle().catch(() => {});
    w.openTab({ type: "ontology", doc: 1 }, "a", "Ontology");
    w.sourceInputs.set(w.tabs[0].id, queue);
    (w as unknown as { forget(docs: number[]): void }).forget([1]);
    flushSync();
    expect(w.tabs).toEqual([]);
    expect(w.saving.dialog).toBeNull();
  });

  it("window_blur_reports_focus_loss", async () => {
    const calls: string[] = [];
    mockIPC((cmd) => {
      calls.push(cmd);
      return null;
    });
    mockWindows("main");
    const w = new Workspace();
    ws = w;
    w.listen();
    window.dispatchEvent(new Event("blur"));
    await until(() => calls.includes("focus_lost"));
  });

  it("focus_loss_settles_input_before_saving", async () => {
    const calls: string[] = [];
    mockIPC((cmd) => {
      calls.push(cmd);
      return null;
    });
    mockWindows("main");
    const w = opened();
    w.listen();
    const queue = new InputQueue(1, 1, 4, async () => {
      calls.push("input_text");
      return { diagnostics: [], seq: 1, version: 5, applied: true, resync: null, joined: [], drafts: [], message: null };
    }, () => false);
    w.inputs.add(queue);
    // Typed, and the focus goes before the pause of 150 ms is over.
    queue.push(ChangeSet.of({ from: 3, insert: "d" }, 3), textOf(3));
    window.dispatchEvent(new Event("blur"));
    await until(() => calls.includes("focus_lost"));
    expect(calls.filter((c) => c === "input_text" || c === "focus_lost")).toEqual(["input_text", "focus_lost"]);
  });

  it("every_window_saves_its_own_text_files_on_focus_loss", async () => {
    mockIPC(() => null);
    mockWindows("editor-main-1");
    const w = new Workspace();
    ws = w;
    let saved = 0;
    w.texts.focusLost = () => void saved++;
    await w.listen();
    window.dispatchEvent(new Event("blur"));
    expect(saved).toBe(1);
  });

  it("focus_loss_with_a_draft_still_lets_the_core_save", async () => {
    const calls: string[] = [];
    mockIPC((cmd) => {
      calls.push(cmd);
      return null;
    });
    mockWindows("main");
    const w = opened();
    await w.listen();
    const queue = new InputQueue(1, 1, 4, async () => {
      throw new Error("nothing goes out");
    }, () => false);
    queue.setDrafts(1);
    w.inputs.add(queue);
    window.dispatchEvent(new Event("blur"));
    await until(() => calls.includes("focus_lost"));
    expect(calls).not.toContain("input_text");
  });

  it("focus_loss_after_the_session_ended_saves_nothing", async () => {
    const calls: string[] = [];
    mockIPC((cmd) => {
      calls.push(cmd);
      return null;
    });
    const w = opened();
    w.session.end();
    await w.saving.focusLost();
    expect(calls).not.toContain("focus_lost");
  });

  it("a_confirmed_page_waits_for_other_windows_before_accepting_input", async () => {
    let finish!: () => void;
    const waiting = new Promise<void>((resolve) => { finish = resolve; });
    let sent = false;
    mockIPC((cmd) => {
      if (cmd !== "answer_settle") return null;
      sent = true;
      return waiting;
    });
    const w = opened();
    const pending = w.saving.settleRequested(7);
    await until(() => sent);
    try {
      expect(document.body.hasAttribute("inert")).toBe(true);
    } finally {
      finish();
      await pending;
    }
    expect(document.body.hasAttribute("inert")).toBe(false);
  });

  it("a_settle_request_sends_typed_input_then_names_what_is_not_taken", async () => {
    const calls: string[] = [];
    let files: string[] | null = null;
    mockIPC((cmd, args) => {
      calls.push(cmd);
      if (cmd === "answer_settle") files = (args as { files: string[] }).files;
      return null;
    });
    mockWindows("main");
    const w = opened();
    await w.listen();
    const queue = new InputQueue(1, 1, 4, async () => {
      calls.push("input_text");
      return { diagnostics: [], seq: 1, version: 5, applied: false, resync: null, joined: [], drafts: [], message: foreign("Unknown class") };
    }, () => false);
    w.inputs.add(queue);
    // Typed right before closing; the core refuses it.
    queue.push(ChangeSet.of({ from: 3, insert: "d" }, 3), textOf(3));
    await w.saving.settleRequested(7);
    expect(calls.indexOf("input_text")).toBeLessThan(calls.indexOf("answer_settle"));
    expect(files).toEqual(["/p/a.ttl"]);
  });

  it("text_typed_while_the_state_of_a_closing_window_is_kept_is_named_unsaved", async () => {
    let files: string[] | null = null;
    let kept: (() => void) | null = null;
    mockIPC((cmd, args) => {
      if (cmd === "set_workspace_part") return new Promise<null>((resolve) => (kept = () => resolve(null)));
      if (cmd === "read_file") return { path: "n.md", text: "one", hash: "h" };
      if (cmd === "answer_settle") files = (args as { files: string[] }).files;
      return null;
    });
    mockWindows("main");
    const w = opened();
    await w.texts.open("n.md");
    w.keepState = () => Promise.resolve(commands.setWorkspacePart({} as WindowPart)).then(() => {});
    const settled = w.saving.settleRequested(5);
    await until(() => kept !== null);
    w.texts.edit("n.md", "typed meanwhile");
    kept!();
    await settled;
    expect(files).toEqual(["n.md"]);
  });

  it("a_settle_request_after_the_session_ended_answers_with_nothing_unsaved", async () => {
    let files: string[] | null = null;
    mockIPC((cmd, args) => {
      if (cmd === "answer_settle") files = (args as { files: string[] }).files;
      if (cmd === "set_unsaved_text") throw new Error("not sent once the session ended");
      return null;
    });
    const w = opened();
    w.session.end();
    await w.saving.settleRequested(4);
    expect(files).toEqual([]);
  });

  it("save_without_asking_fails_with_draft", async () => {
    // Another window asked and the user chose Save: this window has no text files unsaved, but a draft.
    const answers: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd === "answer_close") answers.push(args);
      return null;
    });
    mockWindows("main");
    const w = opened();
    const queue = new InputQueue(1, 1, 4, async () => {
      throw new Error("nothing goes out");
    }, () => false);
    queue.setDrafts(1);
    w.inputs.add(queue);
    w.saving.closeRequested({ attempt: 3, unsaved: [], lost: [], texts: [], ask: false });
    await until(() => answers.length === 1);
    expect(answers).toEqual([{ attempt: 3, answer: "Cancel" }]);
    expect(w.notifications.balloons.map((b) => worded(b.text))).toContain("Input Not Taken Is Not Saved: a.ttl");
  });

  it("refused_save_opens_rel_03_dialog", async () => {
    mockIPC((cmd) => (cmd === "save_all" ? report([failure(1, "ExternallyChanged")]) : null));
    const w = opened();
    expect(await w.saving.saveAll()).toBe(false);
    flushSync();
    expect(title()).toBe("a.ttl Changed on Disk");
    expect(w.externallyChanged).toEqual([1]);
    for (const label of [
      "Take External Changes and Discard Mine",
      "Merge",
      "Keep Mine (Overwrite File on Save)",
    ]) {
      expect(button(label)).toBeTruthy();
    }
  });

  it("dialog_offers_choices_and_sends_command", async () => {
    const calls: [string, unknown][] = [];
    mockIPC((cmd, args) => {
      calls.push([cmd, args]);
      switch (cmd) {
        case "reload_documents":
          return 6;
        case "merge_external":
          return { revision: 7, merged: [{ doc: 1, conflicts: 2, both: [] }], failed: [], losses: [] };
        case "save":
          return report([], [1]);
        default:
          return null;
      }
    });
    const w = opened();
    const external = () => w.saving.externally({ revision: 5, changed: [{ doc: 1, disk: { hash: "h1" } }], resolved: [] });

    external();
    flushSync();
    button("Take External Changes and Discard Mine").click();
    await until(() => calls.some(([cmd]) => cmd === "reload_documents"));
    expect(calls.at(-1)).toEqual(["reload_documents", { docs: [1], discardUnsaved: true }]);

    external();
    flushSync();
    button("Keep Mine (Overwrite File on Save)").click();
    await until(() => calls.some(([cmd]) => cmd === "keep_mine"));
    expect(calls.some(([cmd]) => cmd === "save")).toBe(false);

    external();
    flushSync();
    button("Merge").click();
    await until(() => title() === "a.ttl Merged");
    expect(calls.at(-1)).toEqual(["merge_external", { docs: [1], agreed: [] }]);
    expect(document.body.textContent).toContain("2 changes on disk touched what you changed too");

    // A deleted file cannot be merged; keeping mine recreates it.
    w.saving.dismiss();
    w.saving.externally({ revision: 8, changed: [{ doc: 1, disk: { hash: null } }], resolved: [] });
    flushSync();
    expect(title()).toBe("a.ttl Deleted on Disk");
    expect(document.body.textContent).not.toContain("Merge");
    button("Keep Mine (Recreate File on Save)").click();
    await until(() => calls.filter(([cmd]) => cmd === "keep_mine").length === 2);
  });

  it("keep_mine_answers_only_for_the_documents_it_showed", async () => {
    const calls: [string, unknown][] = [];
    mockIPC((cmd, args) => {
      calls.push([cmd, args]);
      if (cmd === "save_all") return report([failure(1, "ExternallyChanged")]);
      return cmd === "save" ? report([], [1]) : null;
    });
    const w = opened();
    await w.saving.saveAll();
    flushSync();
    // While the question about a.ttl shows, o.ofn is deleted on disk: it waits for its own question.
    w.saving.externally({ revision: 6, changed: [{ doc: 2, disk: { hash: null } }], resolved: [] });
    flushSync();
    expect(title()).toBe("a.ttl Changed on Disk");
    button("Keep Mine (Overwrite File on Save)").click();
    await until(() => calls.some(([cmd]) => cmd === "save"));
    expect(calls.filter(([cmd]) => cmd === "keep_mine" || cmd === "save")).toEqual([
      ["keep_mine", { seen: [{ doc: 1, disk: { hash: "h1" } }] }],
      ["save", { docs: [1], request: { allowRewrite: false } }],
    ]);
    flushSync();
    expect(title()).toBe("o.ofn Deleted on Disk");
    expect(w.externallyChanged).not.toContain(1);
  });

  it("a_document_leaves_a_question_about_several_when_its_file_changes_again", async () => {
    mockIPC(() => null);
    const w = opened();
    w.saving.externally({ revision: 5, changed: [{ doc: 1, disk: { hash: "h1" } }, { doc: 2, disk: { hash: "h2" } }], resolved: [] });
    flushSync();
    expect(title()).toBe("2 Files Changed on Disk");
    // o.ofn is deleted while the question shows: the question is about a.ttl alone, o.ofn waits for its own.
    w.saving.externally({ revision: 6, changed: [{ doc: 2, disk: { hash: null } }], resolved: [] });
    flushSync();
    expect(title()).toBe("a.ttl Changed on Disk");
    w.saving.dismiss();
    flushSync();
    expect(title()).toBe("o.ofn Deleted on Disk");
  });

  it("a_question_follows_its_document_and_goes_when_the_file_is_back", async () => {
    mockIPC(() => null);
    const w = opened();
    w.saving.externally({ revision: 5, changed: [{ doc: 1, disk: { hash: null } }], resolved: [] });
    flushSync();
    expect(title()).toBe("a.ttl Deleted on Disk");
    // Made again: the question is about a changed file now, with Merge.
    w.saving.externally({ revision: 6, changed: [{ doc: 1, disk: { hash: "h2" } }], resolved: [] });
    flushSync();
    expect(title()).toBe("a.ttl Changed on Disk");
    expect(button("Merge")).toBeTruthy();
    expect(w.saving.dialog).toMatchObject({ changes: [{ doc: 1, disk: { hash: "h2" } }] });
    // Back as last read: nothing is left to ask.
    w.saving.externally({ revision: 7, changed: [], resolved: [{ doc: 1, disk: { hash: "h2" } }] });
    flushSync();
    expect(w.saving.dialog).toBeNull();
  });

  it("a_version_settled_late_leaves_the_question_about_a_newer_one", async () => {
    mockIPC(() => null);
    const w = opened();
    const at = (hash: string) => ({ doc: 1, disk: { hash } });
    w.externallyChanged = [1];
    w.saving.externally({ revision: 5, changed: [at("h1")], resolved: [] });
    w.saving.externally({ revision: 6, changed: [at("h2")], resolved: [] });
    w.saving.externally({ revision: 6, changed: [], resolved: [at("h1")] });
    expect(w.saving.dialog).toMatchObject({ type: "external", changes: [at("h2")] });
    expect(w.externallyChanged).toEqual([1]);
    w.saving.externally({ revision: 7, changed: [], resolved: [at("h2")] });
    expect(w.saving.dialog).toBeNull();
    expect(w.externallyChanged).toEqual([]);
  });

  it("a_merge_of_a_newer_version_than_the_one_asked_about_leaves_no_question", async () => {
    const at = (hash: string) => ({ doc: 1, disk: { hash } });
    const w = opened();
    mockIPC((cmd) => {
      if (cmd !== "merge_external") return null;
      // The file changed again before the answer went out: the core knows it, and merges what it reads.
      w.saving.externally({ revision: 6, changed: [at("h2")], resolved: [] });
      w.saving.externally({ revision: 7, changed: [], resolved: [at("h2")] });
      return { revision: 7, merged: [{ doc: 1, conflicts: 0, both: [] }], failed: [], losses: [] };
    });
    w.externallyChanged = [1];
    w.saving.externally({ revision: 5, changed: [at("h1")], resolved: [] });
    await w.saving.merge([1]);
    expect(w.saving.dialog).toBeNull();
    expect(w.externallyChanged).toEqual([]);
  });

  it.each([{ merging: true }, { merging: false }])("retrying_leaves_the_question_waiting_behind (merging: $merging)", async ({ merging }) => {
    const calls: string[] = [];
    mockIPC((cmd) => {
      calls.push(cmd);
      if (cmd === "merge_external") return { revision: 7, merged: [{ doc: 1, conflicts: 0, both: [] }], failed: [], losses: [] };
      return cmd === "save" ? report([], [1]) : null;
    });
    const w = opened();
    w.saving.show({ type: "failed", errors: [failure(1, "Io")], merging });
    w.saving.externally({ revision: 7, changed: [{ doc: 2, disk: { hash: "h2" } }], resolved: [] });
    flushSync();
    expect(title()).toBe(merging ? "a.ttl Not Merged" : "a.ttl Not Saved");
    button("Retry").click();
    await until(() => calls.includes(merging ? "merge_external" : "save"));
    await tick();
    expect(title()).toBe("o.ofn Changed on Disk");
  });

  it("retrying_leaves_the_question_before_closing_unanswered", async () => {
    const calls: [string, unknown][] = [];
    mockIPC((cmd, args) => {
      calls.push([cmd, args]);
      return cmd === "save" ? report([], [1]) : null;
    });
    const w = opened();
    w.saving.show({ type: "failed", errors: [failure(1, "Io")] });
    w.saving.closeRequested({ attempt: 4, unsaved: [2], lost: [], texts: [], ask: true });
    flushSync();
    button("Retry").click();
    await until(() => calls.some(([cmd]) => cmd === "save"));
    await tick();
    expect(w.saving.dialog).toMatchObject({ type: "unsaved", attempt: 4, docs: [2] });
    expect(calls.filter(([cmd]) => cmd === "answer_close")).toEqual([]);
    expect(calls.filter(([cmd]) => cmd === "save").map(([, args]) => (args as { docs: number[] }).docs)).toEqual([[1]]);
  });

  it("a_document_merge_could_not_take_stays_to_be_decided", async () => {
    mockIPC((cmd) =>
      cmd === "merge_external"
        ? { revision: 7, merged: [{ doc: 1, conflicts: 0, both: [] }], failed: [{ ...failure(2, "Io"), message: foreign("o.ofn does not read at line 3") }], losses: [] }
        : null,
    );
    const w = opened();
    w.externallyChanged = [1, 2];
    await w.saving.merge([1, 2]);
    flushSync();
    expect(title()).toBe("o.ofn Not Merged");
    expect(document.body.textContent).toContain("does not read at line 3");
    expect(w.externallyChanged).toEqual([2]);
  });

  it("a_merge_that_leaves_the_values_of_both_names_them", async () => {
    const both = [
      { subject: "Machine", subject_iri: "https://w3id.org/acme/mfg#Machine", property: "rdfs:label", property_iri: "http://www.w3.org/2000/01/rdf-schema#label", mine: ['"machinery"@en'], theirs: ['"apparatus"@en'] },
      { subject: null, subject_iri: null, property: "owl:versionInfo", property_iri: "http://www.w3.org/2002/07/owl#versionInfo", mine: ['"2"'], theirs: ['"3"'] },
    ];
    mockIPC((cmd) => (cmd === "merge_external" ? { revision: 7, merged: [{ doc: 1, conflicts: 0, both }, { doc: 2, conflicts: 0, both: [] }], failed: [], losses: [] } : null));
    const w = opened();
    await w.saving.merge([1, 2]);
    flushSync();
    expect(title()).toBe("a.ttl Merged");
    const items = [...document.querySelectorAll('[aria-label="Values of Both in a.ttl"] li')].map((li) => li.textContent?.replace(/\s+/g, " ").trim());
    expect(items).toEqual(['Machine rdfs:label "machinery"@en (yours), "apparatus"@en (file)', 'a.ttl owl:versionInfo "2" (yours), "3" (file)']);
    expect(document.querySelector('[role="dialog"]')?.textContent, "nothing was kept against the file").not.toContain("your version was kept");
  });

  it("a_merge_that_would_lose_text_asks_and_loses_only_what_was_agreed_to", async () => {
    const losses = [{ doc: 1, texts: ["# my note"] }];
    const asked: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd !== "merge_external") return null;
      asked.push(args);
      const agreed = (args as { agreed: unknown[] }).agreed.length > 0;
      return { revision: 7, merged: agreed ? [{ doc: 1, conflicts: 0, both: [] }] : [], failed: [], losses: agreed ? [] : losses };
    });
    const w = opened();
    w.externallyChanged = [1];
    await w.saving.merge([1]);
    flushSync();
    expect(title()).toBe("Merge a.ttl and Lose Text?");
    expect(document.body.textContent).toContain("# my note");
    // Not merged, so still to be decided about.
    expect(w.externallyChanged).toEqual([1]);
    button("Merge Anyway").click();
    await until(() => w.externallyChanged.length === 0);
    expect(asked).toEqual([{ docs: [1], agreed: [] }, { docs: [1], agreed: losses }]);
    expect(w.saving.dialog).toBeNull();
  });

  it("merge_promises_comments_and_order_only_where_noesis_keeps_them", async () => {
    const losses = [1, 2].map((doc) => ({ doc, texts: [`# of ${doc}`] }));
    mockIPC((cmd, args) => {
      if (cmd !== "merge_external") return null;
      const { docs } = args as { docs: number[] };
      return { revision: 7, merged: [], failed: [], losses: losses.filter((loss) => docs.includes(loss.doc)) };
    });
    const w = opened();
    const files = project().documents.map((doc) => ({ ...doc, key: doc.id === 2 ? "o.owx" : doc.key, path: doc.id === 2 ? shownAt("/p/o.owx") : doc.path, keeps_text: doc.id === 1 }));
    w.project = { ...project(), documents: files };
    const kept = "Merge takes the file on disk, with its comments and order, and puts your changes into it.";
    const anew = "Noesis writes o.owx anew when saving: Merge takes the content on disk and puts your changes into it, but not its comments and order.";
    const both = "Where both replaced the same label or superclass, both versions stay";
    const lost = "The merged text is the one of the file on disk with your changed axioms.";
    const lostAnew = "Noesis writes o.owx anew when saving, without its comments.";
    for (const docs of [[1], [2], [1, 2]]) {
      const says = (text: string, when: boolean) =>
        expect(document.querySelector('[role="dialog"]')?.textContent?.includes(text), `${docs.join()}: ${text}`).toBe(when);
      w.saving.show({ type: "external", deleted: false, changes: docs.map((doc) => ({ doc, disk: { hash: "h" } })), saving: [] });
      flushSync();
      says(kept, docs.includes(1));
      says(anew, docs.includes(2));
      says(both, true);
      w.saving.dismiss();
      await w.saving.merge(docs);
      flushSync();
      says(lost, docs.includes(1));
      says(lostAnew, docs.includes(2));
      w.saving.dismiss();
      flushSync();
    }
  });

  it("a_merge_takes_what_was_just_typed_along", async () => {
    const calls: string[] = [];
    mockIPC((cmd) => {
      calls.push(cmd);
      return cmd === "merge_external" ? { revision: 7, merged: [{ doc: 1, conflicts: 0, both: [] }], failed: [], losses: [] } : null;
    });
    const w = opened();
    const send = async (): Promise<InputResult> => {
      calls.push("input_text");
      return { diagnostics: [], seq: 1, version: 6, applied: true, resync: null, joined: [], drafts: [], message: null };
    };
    const queue = new InputQueue(1, 1, 4, send, () => false);
    w.inputs.add(queue);
    queue.push(ChangeSet.of({ from: 3, insert: "d" }, 3), textOf(3));
    await w.saving.merge([1]);
    expect(calls).toEqual(["input_text", "merge_external"]);
  });

  it("a_document_with_typed_text_the_core_did_not_take_is_not_merged", async () => {
    const asked: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd !== "merge_external") return null;
      asked.push(args);
      return { revision: 7, merged: [{ doc: 2, conflicts: 0, both: [] }], failed: [], losses: [] };
    });
    const w = opened();
    const queue = refusedInput(w);
    w.externallyChanged = [1, 2];
    await w.saving.merge([1, 2]);
    flushSync();
    expect(asked).toEqual([{ docs: [2], agreed: [] }]);
    expect(title()).toBe("a.ttl Not Merged");
    expect(document.body.textContent).toContain("what you typed in the source text is not taken yet; merge again once it is, or undo it");
    expect(w.externallyChanged).toEqual([1]);
    expect(queue.holdsUntaken()).toBe(true);
  });

  it("a_question_that_comes_while_another_is_answered_stays", async () => {
    const answers: { click: string; command: string; answer: unknown }[] = [
      { click: "Merge", command: "merge_external", answer: { revision: 7, merged: [{ doc: 1, conflicts: 0, both: [] }], failed: [], losses: [] } },
      { click: "Take External Changes and Discard Mine", command: "reload_documents", answer: null },
    ];
    for (const { click, command, answer } of answers) {
      let resolve: (answer: unknown) => void = () => {};
      const pending = new Promise<unknown>((r) => (resolve = r));
      let asked = false;
      mockIPC((cmd) => {
        if (cmd !== command) return null;
        asked = true;
        return pending;
      });
      const w = opened();
      w.externallyChanged = [1];
      w.saving.externally({ revision: 5, changed: [{ doc: 1, disk: { hash: "h1" } }], resolved: [] });
      flushSync();
      button(click).click();
      await until(() => asked);
      // The file changes once more before the answer to the first version is there.
      w.saving.externally({ revision: 6, changed: [{ doc: 1, disk: { hash: "h2" } }], resolved: [] });
      resolve(answer);
      // The answer is taken once the marks of the documents are renewed after it.
      await pending;
      await new Promise((done) => setTimeout(done, 0));
      flushSync();
      expect(w.saving.dialog, command).toMatchObject({ type: "external", changes: [{ doc: 1, disk: { hash: "h2" } }] });
      expect(w.externallyChanged, command).toEqual([1]);
      w.stop();
      cleanUp();
    }
  });

  it("keep_mine_after_refused_save_saves_at_once", async () => {
    const calls: string[] = [];
    mockIPC((cmd) => {
      calls.push(cmd);
      if (cmd === "save_all") return report([failure(1, "ExternallyDeleted")]);
      return cmd === "save" ? report([], [1]) : null;
    });
    const w = opened();
    await w.saving.saveAll();
    flushSync();
    button("Keep Mine (Recreate File on Save)").click();
    await until(() => calls.includes("save"));
    expect(calls.indexOf("keep_mine")).toBeLessThan(calls.indexOf("save"));
  });

  it("a_late_keep_mine_answer_saves_nothing_after_its_session_ends", async () => {
    const calls: string[] = [];
    let answer!: () => void;
    mockIPC((cmd) => {
      calls.push(cmd);
      if (cmd === "save_all") return report([failure(1, "ExternallyDeleted")]);
      if (cmd === "keep_mine") return new Promise<null>((resolve) => { answer = () => resolve(null); });
      return cmd === "save" ? report([], [1]) : null;
    });
    const w = opened();
    await w.saving.saveAll();
    flushSync();
    const session = w.session;
    button("Keep Mine (Recreate File on Save)").click();
    await until(() => answer !== undefined);
    session.end();
    answer();
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(calls).not.toContain("save");
  });

  it("hint_once_per_document", async () => {
    const calls: [string, unknown][] = [];
    mockIPC((cmd, args) => {
      calls.push([cmd, args]);
      if (cmd === "save_all") return report([failure(2, "RewriteNeedsConfirmation")], [1]);
      return cmd === "save" ? report([], [2]) : null;
    });
    const w = opened();
    await w.saving.saveAll();
    flushSync();
    expect(title()).toBe("Save o.ofn");
    expect(document.body.textContent).toContain("You are asked once per file.");
    button("Reformat and Save").click();
    await until(() => calls.some((c) => (c as unknown[])[0] === "save"));
    // The core remembers the answer for the document; the UI sends it once.
    expect(calls.at(-1)).toEqual(["save", { docs: [2], request: { allowRewrite: true } }]);
    flushSync();
    expect(title()).toBeNull();
  });

  it("other_failures_are_listed", async () => {
    mockIPC((cmd) => (cmd === "save_all" ? report([failure(1, "Io")]) : null));
    const w = opened();
    await w.saving.saveAll();
    flushSync();
    expect(title()).toBe("a.ttl Not Saved");
    button("OK").click();
    flushSync();
    expect(title()).toBeNull();
  });

  it("auto_save_failure_goes_to_the_status_bar", async () => {
    const calls: unknown[] = [];
    mockIPC(
      (cmd, args) => {
        calls.push([cmd, args]);
        return cmd === "save" ? report([], [1]) : null;
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    const w = opened();
    w.listen();
    await emitCore("AutoSaveFailed", report([failure(1, "Io")]));
    await until(() => w.notice !== null);
    // No dialog of its own.
    expect(title()).toBeNull();
    expect(w.notice?.kind).toBe("warning");
    expect(noticeText(w)).toBe("Auto-Save Failed: a.ttl");
    w.notice?.action?.();
    flushSync();
    expect(title()).toBe("a.ttl Not Saved");
    button("Retry").click();
    await until(() => calls.some((c) => (c as unknown[])[0] === "save"));
    expect(calls).toContainEqual(["save", { docs: [1], request: { allowRewrite: false } }]);
  });

  it("unsaved_changes_question", async () => {
    const answers: unknown[] = [];
    let saved = false;
    mockIPC((cmd, args) => {
      if (cmd === "answer_close") answers.push(args);
      if (cmd === "save") return saved ? report([], [1]) : report([failure(1, "Io")]);
      return null;
    });
    const w = opened();
    const ask = (attempt: number) => {
      w.saving.closeRequested({ attempt, unsaved: [1], lost: [], texts: ["/p/notes.md"], ask: true });
      flushSync();
    };
    // „Don't Save“: the changes may go; nothing is saved.
    ask(1);
    expect(title()).toBe("p Has Unsaved Changes");
    expect(document.body.textContent).toContain("notes.md");
    button("Don't Save").click();
    await until(() => answers.length === 1);
    // „Cancel“ and a failed „Save All“ keep the window open.
    ask(2);
    button("Cancel").click();
    await until(() => answers.length === 2);
    ask(3);
    button("Save All").click();
    await until(() => answers.length === 3);
    expect(answers).toEqual([
      { attempt: 1, answer: "Discard" },
      { attempt: 2, answer: "Cancel" },
      { attempt: 3, answer: "Cancel" },
    ]);
    w.saving.dismiss();
    saved = true;
    ask(4);
    button("Save All").click();
    await until(() => answers.length === 4);
    expect(answers[3]).toEqual({ attempt: 4, answer: "Save" });
  });

  it("files_of_one_name_are_told_apart_wherever_they_are_named", async () => {
    mockIPC(() => null);
    const w = opened();
    const files = ["/p/a/x.ttl", "/p/b/x.ttl", "/p/y.ttl"];
    w.project = {
      ...project(),
      documents: files.map((path, i) => ({ ...project().documents[0], id: i + 1, path: shownAt(path), key: path.slice(3) })),
    };
    w.saving.closeRequested({ attempt: 1, unsaved: [1, 2, 3], lost: [], texts: ["c/y.ttl"], ask: true });
    flushSync();
    expect(document.querySelector(".files")?.textContent).toBe("a/x.ttl, b/x.ttl, y.ttl, c/y.ttl");
    w.saving.dismiss();
    // One file alone says which it is, too.
    w.saving.autoSaveFailed(report([failure(2, "Io")]));
    expect(noticeText(w)).toContain("b/x.ttl");
  });

  it("closing_the_window_saves_all_first", async () => {
    const calls: string[] = [];
    mockIPC(
      (cmd) => {
        calls.push(cmd);
        return cmd === "save" ? report([], [1]) : null;
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    const w = opened();
    w.listen();
    await emit("close-requested-event", { attempt: 1, unsaved: [1], lost: [], texts: [], ask: true });
    await until(() => title() === "p Has Unsaved Changes");
    button("Save All").click();
    await until(() => calls.includes("answer_close"));
    expect(calls.indexOf("save")).toBeLessThan(calls.indexOf("answer_close"));
  });

  it("a_save_that_ends_in_a_question_keeps_the_closing_window_open", async () => {
    const answers: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd === "answer_close") answers.push(args);
      return cmd === "save" ? report([failure(1, "ExternallyChanged")]) : null;
    });
    const w = opened();
    w.saving.closeRequested({ attempt: 1, unsaved: [1], lost: [], texts: [], ask: true });
    await w.saving.answerUnsaved(true);
    expect(answers).toEqual([{ attempt: 1, answer: "Cancel" }]);
    expect(w.saving.dialog).toMatchObject({ type: "external", changes: [{ doc: 1 }], saving: [1] });
  });

  it("save_all_in_the_question_saves_only_what_it_names", async () => {
    // Document 2 is unsaved too: its file is gone, and another window asks about it.
    const saved: unknown[] = [];
    const answers: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd === "answer_close") answers.push(args);
      if (cmd === "save_all") return report([failure(2, "Io")]);
      if (cmd === "save") {
        saved.push((args as { docs: number[] }).docs);
        return report([], (args as { docs: number[] }).docs);
      }
      return null;
    });
    const w = opened();
    w.know([1, 2].map((id) => ({ id, name: `d${id}`, path: shownAt(`/p/${id}.ttl`), editable: true, dirty: true, gone: id === 2 })));
    // The text of this window only.
    w.saving.closeRequested({ attempt: 1, unsaved: [], lost: [], texts: ["n.md"], ask: true });
    await w.saving.answerUnsaved(true);
    expect(saved).toEqual([]);
    expect(answers).toEqual([{ attempt: 1, answer: "Save" }]);
    // A document, and typed text of another one that the core takes now.
    let sent = 0;
    const queue = new InputQueue(2, 2, 4, async () => {
      sent++;
      return { diagnostics: [], seq: 1, version: 6, applied: true, resync: null, joined: [], drafts: [], message: null };
    }, () => false);
    w.inputs.add(queue);
    queue.push(ChangeSet.of({ from: 3, insert: "d" }, 3), textOf(3));
    w.saving.closeRequested({ attempt: 2, unsaved: [1], lost: [], texts: [], ask: true });
    await w.saving.answerUnsaved(true);
    expect(sent).toBe(1);
    expect(saved).toEqual([[1, 2]]);
    expect(answers[1]).toEqual({ attempt: 2, answer: "Save" });
  });

  it("a_deleted_ontology_that_cannot_be_saved_is_named_before_closing", async () => {
    const calls: string[] = [];
    const answers: unknown[] = [];
    mockIPC((cmd, args) => {
      calls.push(cmd);
      if (cmd === "answer_close") answers.push(args);
      return cmd === "save" ? report([], [1]) : null;
    });
    const w = opened();
    w.saving.closeRequested({ attempt: 1, unsaved: [], lost: [2], texts: [], ask: true });
    flushSync();
    expect(title()).toBe("o.ofn Deleted on Disk");
    expect(document.body.textContent).not.toContain("Save All");
    button("Close").click();
    await until(() => answers.length === 1);
    expect(answers).toEqual([{ attempt: 1, answer: "Discard" }]);
    expect(calls).not.toContain("save");
    // Beside something to save.
    w.saving.closeRequested({ attempt: 2, unsaved: [1], lost: [2], texts: [], ask: true });
    flushSync();
    expect(document.body.textContent).toContain("Save the changes to a.ttl before closing?");
    expect(document.body.textContent).toContain("o.ofn");
    button("Save All").click();
    await until(() => answers.length === 2);
    expect(answers[1]).toEqual({ attempt: 2, answer: "Save" });
  });

  it("asked_again_shows_the_question_once", async () => {
    mockIPC(() => null);
    const w = opened();
    w.saving.closeRequested({ attempt: 1, unsaved: [1], lost: [], texts: [], ask: true });
    w.saving.closeRequested({ attempt: 1, unsaved: [1], lost: [], texts: [], ask: true });
    flushSync();
    expect(title()).toBe("p Has Unsaved Changes");
    w.saving.dismiss();
    flushSync();
    expect(title()).toBeNull();
  });

  it("a_window_saves_its_text_without_asking_when_another_asked", async () => {
    const answers: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd === "answer_close") answers.push(args);
      return null;
    });
    const w = opened();
    w.saving.closeRequested({ attempt: 5, unsaved: [], lost: [], texts: [], ask: false });
    // Asked again while it saves: one save, one answer.
    w.saving.closeRequested({ attempt: 5, unsaved: [], lost: [], texts: [], ask: false });
    await until(() => answers.length === 1);
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(answers).toEqual([{ attempt: 5, answer: "Save" }]);
    flushSync();
    expect(title()).toBeNull();
  });

  it("question_about_closing_ending_with_its_project_answers_cancel", async () => {
    const answers: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd === "answer_close") answers.push(args);
      return null;
    });
    const w = opened();
    w.saving.show({ type: "failed", errors: [failure(1, "Io")] });
    w.saving.closeRequested({ attempt: 7, unsaved: [1], lost: [], texts: [], ask: true });
    // The project ends while the question waits behind another dialog: the app hears „Cancel“, not nothing.
    w.session.end();
    await until(() => answers.length === 1);
    expect(answers).toEqual([{ attempt: 7, answer: "Cancel" }]);
  });
});

describe("saves at the same time", () => {
  it("saving_stays_busy_until_the_last_save_answered", async () => {
    const answers: ((report: SaveReport) => void)[] = [];
    mockIPC((cmd) => (cmd === "save" ? new Promise<SaveReport>((resolve) => answers.push(resolve)) : null));
    const w = opened();
    const first = w.saving.save([1]);
    const second = w.saving.save([1]);
    await until(() => answers.length === 2);
    expect(w.saving.busy).toBe(true);
    answers[0](report([], [1]));
    await first;
    expect(w.saving.busy).toBe(true);
    answers[1](report([], [1]));
    await second;
    expect(w.saving.busy).toBe(false);
  });
});
