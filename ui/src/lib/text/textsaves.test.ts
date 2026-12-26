// Saving a text file: one write per file at a time, the text confirmed is the one written, and saving everything
// ends only when nothing is left unsaved.

import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { afterEach, describe, expect, it, vi } from "vitest";
import { TextBuffers } from "./textbuffers.svelte";
import { uiSettings } from "../settings.svelte";
import { cleanUp, uiSettingsOf } from "../../test/helpers";
import { foreign } from "../i18n/i18n.svelte";

afterEach(() => cleanUp());

/** The windows follow `autoSave` of the user's settings. */
const autoSave = (onFocusLoss: boolean, afterIdle: number | null) => (uiSettings.current = uiSettingsOf({ autoSave: { onFocusLoss, afterIdle } }));

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((yes, no) => {
    resolve = yes;
    reject = no;
  });
  return { resolve, reject, promise };
}

const host = () => ({ notify: vi.fn(), report: vi.fn(), askConflict: vi.fn(), changed: vi.fn(), shows: () => true });

/** Buffers over a disk whose writes answer when the test says; `written` holds what each write carried. */
function buffers() {
  const writes: { text: string; expected: string | null; done: ReturnType<typeof deferred<string>> }[] = [];
  mockWindows("main");
  mockIPC((cmd, args) => {
    const a = args as { path: string; text: string; expected: { hash: string | null } };
    if (cmd === "read_file") return { path: a.path, text: "zero", hash: "h0" };
    if (cmd === "write_file") {
      const done = deferred<string>();
      writes.push({ text: a.text, expected: a.expected.hash, done });
      return done.promise;
    }
    return null;
  });
  return { texts: new TextBuffers(host()), writes };
}

async function settle() {
  for (let i = 0; i < 5; i++) await new Promise((resolve) => setTimeout(resolve, 0));
}

describe("saving text files", () => {
  it("save_all_keeps_an_edit_back_to_the_original_during_a_write", async () => {
    const first = deferred<string>();
    const writes: string[] = [];
    mockWindows("main");
    mockIPC((cmd, args) => {
      if (cmd !== "write_file") return null;
      writes.push((args as { text: string }).text);
      return writes.length === 1 ? first.promise : "h2";
    });
    const texts = new TextBuffers(host());
    texts.seed("a", { text: "zero", saved: "zero", hash: "h0" });
    texts.edit("a", "one");
    const saving = texts.save("a");
    await vi.waitFor(() => expect(writes).toEqual(["one"]));
    texts.edit("a", "zero");
    const all = texts.saveAll();
    first.resolve("h1");
    await saving;
    expect(await all).toBe(true);
    expect(writes).toEqual(["one", "zero"]);
    expect(texts.unsaved()).toEqual([]);
  });

  it("a_watcher_read_started_before_a_save_cannot_revert_it", async () => {
    const read = deferred<{ path: string; text: string; hash: string }>();
    let reads = 0;
    mockWindows("main");
    mockIPC((cmd) => {
      if (cmd === "read_file") return ++reads === 1 ? read.promise : { path: "a", text: "one", hash: "h1" };
      return cmd === "write_file" ? "h1" : null;
    });
    const texts = new TextBuffers(host());
    texts.seed("a", { text: "zero", saved: "zero", hash: "h0" });
    texts.edit("a", "one");
    const refresh = texts.filesChanged([""]);
    expect(reads).toBe(1);
    expect(await texts.save("a")).toBe(true);
    read.resolve({ path: "a", text: "zero", hash: "h0" });
    await refresh;
    const buffer = texts.get("a");
    expect([buffer?.text, buffer?.saved, buffer?.hash]).toEqual(["one", "one", "h1"]);
  });

  it("disabling_idle_save_stops_an_already_scheduled_write", async () => {
    vi.useFakeTimers();
    try {
      const { texts, writes } = buffers();
      autoSave(false, 2);
      await texts.open("a");
      texts.edit("a", "one");
      await vi.advanceTimersByTimeAsync(1000);
      autoSave(false, null);
      texts.edit("a", "two");
      await vi.advanceTimersByTimeAsync(2000);
      expect(writes.map((write) => write.text)).toEqual([]);
    } finally {
      vi.useRealTimers();
    }
  });

  it("a_watcher_refresh_preserves_the_pending_reload_decision", async () => {
    const first = deferred<{ path: string; text: string; hash: string }>();
    let reads = 0;
    mockIPC(() => ++reads === 1 ? first.promise : { path: "a", text: "latest", hash: "h2" });
    const texts = new TextBuffers(host());
    texts.seed("a", { text: "mine", saved: "zero", hash: "h0" });
    const loading = texts.reload("a");
    await texts.filesChanged([""]);
    first.resolve({ path: "a", text: "older", hash: "h1" });
    await loading;
    expect(texts.get("a")?.text).toBe("latest");
    expect(texts.unsaved()).toEqual([]);
  });

  it("reload_preserves_input_typed_while_reading", async () => {
    const read = deferred<{ path: string; text: string; hash: string }>();
    mockIPC(() => read.promise);
    const page = host();
    const texts = new TextBuffers(page);
    texts.seed("a", { text: "mine", saved: "zero", hash: "h0" });
    const loading = texts.reload("a");
    texts.edit("a", "newer");
    read.resolve({ path: "a", text: "theirs", hash: "h1" });
    await loading;
    const buffer = texts.get("a");
    expect([buffer?.text, buffer?.saved, buffer?.dirty]).toEqual(["newer", "zero", true]);
    expect(page.askConflict).toHaveBeenCalledWith("a", { hash: "h1" });
  });

  it("an_old_reload_cannot_report_success_for_a_reopened_buffer", async () => {
    const read = deferred<{ path: string; text: string; hash: string }>();
    mockIPC(() => read.promise);
    const page = host();
    const texts = new TextBuffers(page);
    texts.seed("a", { text: "mine", saved: "zero", hash: "h0" });
    const loading = texts.reload("a");
    texts.release("a");
    texts.seed("a", { text: "newer", saved: "zero", hash: "h0" });
    page.changed.mockClear();
    read.resolve({ path: "a", text: "stale", hash: "h1" });
    await loading;
    expect(page.changed).not.toHaveBeenCalled();
    expect(texts.get("a")?.text).toBe("newer");
  });

  it("a_late_missing_file_cannot_clear_a_newer_watcher_hash", async () => {
    const first = deferred<null>();
    let reads = 0;
    mockIPC(() => ++reads === 1 ? first.promise : { path: "a", text: "new", hash: "h2" });
    const texts = new TextBuffers(host());
    texts.seed("a", { text: "zero", saved: "zero", hash: "h0" });
    const older = texts.filesChanged([""]);
    await texts.filesChanged([""]);
    first.reject({ code: "NotFound" });
    await older;
    expect([texts.get("a")?.text, texts.get("a")?.hash]).toEqual(["new", "h2"]);
  });

  it("switching_idle_save_back_on_does_not_revive_a_cancelled_timer", async () => {
    vi.useFakeTimers();
    try {
      const { texts, writes } = buffers();
      autoSave(false, 2);
      await texts.open("a");
      texts.edit("a", "one");
      await vi.advanceTimersByTimeAsync(500);
      autoSave(false, null);
      await vi.advanceTimersByTimeAsync(500);
      autoSave(false, 2);
      await vi.advanceTimersByTimeAsync(2000);
      expect(writes).toHaveLength(0);
    } finally {
      vi.useRealTimers();
    }
  });

  it("a_failed_write_after_undo_keeps_the_confirmed_disk_base", async () => {
    const { texts, writes } = buffers();
    await texts.open("a");
    texts.edit("a", "one");
    const writing = texts.save("a");
    texts.edit("a", "zero");
    expect(texts.unsaved()).toEqual(["a"]);
    const saving = texts.saveAll();
    await settle();
    writes[0].done.reject({ code: "Io", message: foreign("disk full") });
    expect(await Promise.all([writing, saving])).toEqual([false, false]);
    expect(texts.unsaved()).toEqual([]);
    expect(texts.get("a")?.hash).toBe("h0");
    expect(writes).toHaveLength(1);
  });

  it("idle_save_honors_a_longer_delay_and_disabling_without_an_edit", async () => {
    vi.useFakeTimers();
    try {
      const { texts, writes } = buffers();
      autoSave(false, 2);
      await texts.open("a");
      texts.edit("a", "one");
      await vi.advanceTimersByTimeAsync(1000);
      autoSave(false, 5);
      await vi.advanceTimersByTimeAsync(3999);
      expect(writes).toHaveLength(0);
      await vi.advanceTimersByTimeAsync(1);
      expect(writes.map((w) => w.text)).toEqual(["one"]);
      writes[0].done.resolve("h1");
      await vi.advanceTimersByTimeAsync(1);
      texts.edit("a", "two");
      autoSave(false, null);
      await vi.advanceTimersByTimeAsync(6000);
      expect(writes).toHaveLength(1);
    } finally {
      vi.useRealTimers();
    }
  });

  it("a_save_while_one_writes_waits_and_writes_the_text_of_its_turn", async () => {
    const { texts, writes } = buffers();
    await texts.open("a");
    texts.edit("a", "one");
    const first = texts.save("a");
    texts.edit("a", "two");
    const second = texts.save("a");
    texts.edit("a", "three");
    const third = texts.save("a");
    await settle();
    // One write at a time.
    expect(writes.map((w) => w.text)).toEqual(["one"]);
    writes[0].done.resolve("h1");
    await settle();
    // The saves asked meanwhile share one write, of the text as it is now.
    expect(writes.map((w) => w.text)).toEqual(["one", "three"]);
    writes[1].done.resolve("h3");
    expect(await Promise.all([first, second, third])).toEqual([true, true, true]);
    expect(texts.get("a")).toMatchObject({ text: "three", saved: "three", hash: "h3" });
    expect(texts.unsaved()).toEqual([]);
  });

  it("the_text_confirmed_is_the_one_written_not_an_older_one", async () => {
    const { texts, writes } = buffers();
    await texts.open("a");
    texts.edit("a", "one");
    const first = texts.save("a");
    texts.edit("a", "two");
    await settle();
    writes[0].done.resolve("h1");
    await first;
    expect(texts.get("a")).toMatchObject({ text: "two", saved: "one", hash: "h1" });
    expect(texts.unsaved()).toEqual(["a"]);
  });

  it("save_all_saves_what_was_typed_while_it_saved", async () => {
    const { texts, writes } = buffers();
    await texts.open("a");
    texts.edit("a", "one");
    const all = texts.saveAll();
    await settle();
    texts.edit("a", "two");
    writes[0].done.resolve("h1");
    await settle();
    expect(writes.map((w) => w.text)).toEqual(["one", "two"]);
    writes[1].done.resolve("h2");
    expect(await all).toBe(true);
    expect(texts.unsaved()).toEqual([]);
  });

  it("save_all_ends_false_when_a_write_fails", async () => {
    const { texts, writes } = buffers();
    await texts.open("a");
    await texts.open("b");
    texts.edit("a", "one");
    texts.edit("b", "uno");
    const all = texts.saveAll();
    await settle();
    writes[0].done.resolve("h1");
    writes[1].done.reject({ code: "Io", message: foreign("disk full") });
    expect(await all).toBe(false);
    expect(texts.unsaved()).toEqual(["b"]);
  });

  it("save_all_with_nothing_unsaved_writes_nothing", async () => {
    const { texts, writes } = buffers();
    await texts.open("a");
    expect(await texts.saveAll()).toBe(true);
    expect(writes).toEqual([]);
  });

  it("a_save_waiting_for_a_text_closed_without_saving_writes_nothing", async () => {
    const { texts, writes } = buffers();
    await texts.open("a");
    texts.edit("a", "one");
    const first = texts.save("a");
    texts.edit("a", "discarded");
    const second = texts.save("a");
    texts.release("a");
    await settle();
    writes[0].done.resolve("h1");
    expect(await Promise.all([first, second])).toEqual([true, true]);
    expect(writes.map((w) => w.text)).toEqual(["one"]);
  });

  it("a_save_waiting_behind_a_conflict_asks_once_unless_it_overwrites", async () => {
    const { texts, writes } = buffers();
    await texts.open("a");
    texts.edit("a", "one");
    const first = texts.save("a");
    const second = texts.save("a");
    await settle();
    writes[0].done.reject({ code: "Conflict", message: foreign("changed on disk"), disk: { hash: "theirs" } });
    expect(await Promise.all([first, second])).toEqual([false, false]);
    expect(writes).toHaveLength(1);
    // „Overwrite“ asked while a plain write runs: it writes after that one, over the version on disk it was for.
    const plain = texts.save("a", { hash: "theirs" });
    texts.edit("a", "two");
    const over = texts.save("a", { hash: "theirs" });
    await settle();
    writes[1].done.resolve("h1");
    await settle();
    expect(writes.map((w) => w.text)).toEqual(["one", "one", "two"]);
    expect(writes.map((w) => w.expected)).toEqual(["h0", "theirs", "theirs"]);
    writes[2].done.resolve("h2");
    expect(await Promise.all([plain, over])).toEqual([true, true]);
    expect(texts.get("a")).toMatchObject({ saved: "two", hash: "h2" });
  });

  it("a_failed_write_lets_the_next_save_write_again", async () => {
    const { texts, writes } = buffers();
    await texts.open("a");
    texts.edit("a", "one");
    const first = texts.save("a");
    await settle();
    writes[0].done.reject({ code: "Io", message: foreign("disk full") });
    expect(await first).toBe(false);
    const again = texts.save("a");
    await settle();
    writes[1].done.resolve("h1");
    expect(await again).toBe(true);
    expect(texts.get("a")).toMatchObject({ saved: "one", hash: "h1" });
  });

  it("focus_loss_saves_only_with_its_switch_on", async () => {
    const { texts, writes } = buffers();
    await texts.open("a");
    texts.edit("a", "one");
    // Before the settings are known, nothing saves by itself.
    texts.focusLost();
    await settle();
    expect(writes).toEqual([]);
    autoSave(false, null);
    texts.focusLost();
    await settle();
    expect(writes).toEqual([]);
    autoSave(true, null);
    texts.focusLost();
    await settle();
    expect(writes.map((w) => w.text)).toEqual(["one"]);
  });

  it("a_quiet_time_saves_once_no_text_changed_for_it", async () => {
    vi.useFakeTimers();
    try {
      const { texts, writes } = buffers();
      autoSave(false, 2);
      await texts.open("a");
      texts.edit("a", "one");
      await vi.advanceTimersByTimeAsync(1000);
      texts.edit("a", "two");
      await vi.advanceTimersByTimeAsync(1999);
      expect(writes).toEqual([]);
      await vi.advanceTimersByTimeAsync(1);
      expect(writes.map((w) => w.text)).toEqual(["two"]);
    } finally {
      vi.useRealTimers();
    }
  });

  it("nothing_saves_a_deleted_file_by_itself", async () => {
    const { texts, writes } = buffers();
    autoSave(true, null);
    // Known to be gone, unchanged and changed.
    texts.seed("a", { text: "zero", saved: "zero", hash: null });
    texts.seed("b", { text: "one", saved: "zero", hash: null });
    expect(texts.unsaved()).toEqual(["a", "b"]);
    texts.focusLost();
    await settle();
    expect(writes).toEqual([]);
    const all = texts.saveAll();
    await settle();
    expect(writes.map((w) => [w.text, w.expected])).toEqual([["zero", null], ["one", null]]);
    writes.forEach((w, i) => w.done.resolve(`h${i}`));
    expect(await all).toBe(true);
  });

  it("a_deletion_a_save_finds_creates_the_file_only_if_the_save_was_asked_for", async () => {
    const gone = { code: "Conflict", message: foreign("changed"), disk: { hash: null } };
    const { texts, writes } = buffers();
    autoSave(true, null);
    await texts.open("a");
    texts.edit("a", "one");
    texts.focusLost();
    await settle();
    // A save asked for while the one by itself is under way is not lost with it.
    const asked = texts.save("a");
    writes[0].done.reject(gone);
    await settle();
    expect(writes.map((w) => w.expected)).toEqual(["h0", null]);
    writes[1].done.resolve("h1");
    expect(await asked).toBe(true);
    // By itself alone: the text stays, nothing is written and nothing asked.
    texts.edit("a", "two");
    texts.focusLost();
    await settle();
    writes[2].done.reject(gone);
    await settle();
    expect(writes).toHaveLength(3);
    expect(texts.get("a")).toMatchObject({ text: "two", hash: null, external: null, dirty: true });
    // Asked for, the deletion found by the save itself.
    texts.seed("a", { text: "two", saved: "one", hash: "h1" });
    const found = texts.save("a");
    await settle();
    writes[3].done.reject(gone);
    await settle();
    writes[4].done.resolve("h2");
    expect(await found).toBe(true);
    expect(writes[4].expected).toBeNull();
  });
});
