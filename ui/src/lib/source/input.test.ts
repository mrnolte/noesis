import { ChangeSet, EditorSelection, EditorState, Text } from "@codemirror/state";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { InputDto, InputResult, Message } from "../api/bindings";
import { editsOf, external, InputQueue, NotTaken, smallestChange, typedDrafts, type Kept, type Untaken } from "./input";
import { textOf } from "../../test/helpers";
import { foreign, worded } from "../i18n/i18n.svelte";

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

function insert(length: number, at: number, text: string): ChangeSet {
  return ChangeSet.of({ from: at, insert: text }, length);
}

describe("source input", () => {
  it("joined_line_breaks_follow_with_what_was_typed_meanwhile", async () => {
    let answer: (result: InputResult) => void = () => undefined;
    const sent: InputDto[] = [];
    const joined: number[][] = [];
    const queue = new InputQueue(
      3, 1,
      1,
      (input) => (sent.push(input), new Promise<InputResult>((resolve) => (answer = resolve))),
      () => false,
      { joined: (positions) => joined.push(positions) },
    );
    // "x␍q␊y" without q: the core has one `\r\n`, the editor two line breaks.
    queue.push(ChangeSet.of({ from: 2, to: 3, insert: "" }, 5), textOf(5));
    await vi.advanceTimersByTimeAsync(150);
    queue.push(ChangeSet.of({ from: 4, insert: "Z" }, 4), textOf(4));
    answer({ diagnostics: [], seq: 1, version: 2, applied: true, resync: null, joined: [1], drafts: [], message: null });
    await vi.advanceTimersByTimeAsync(0);
    expect(joined).toEqual([[1]]);
    const change = queue.joinChange([1], 5);
    expect(change.apply(Text.of(["x", "", "yZ"])).toString()).toBe("x\nyZ");
    await vi.advanceTimersByTimeAsync(150);
    expect(sent[1].edits).toEqual([{ from: 3, to: 3, text: "Z" }]);
  });

  it("collision_keeps_input_as_draft", async () => {
    let answer: (result: InputResult) => void = () => undefined;
    const kept: Kept[] = [];
    const queue = new InputQueue(
      3,
      1,
      1,
      () => new Promise<InputResult>((resolve) => (answer = resolve)),
      (_text, _version, k) => (kept.push(k), true),
    );
    queue.push(insert(3, 3, "d"), textOf(3));
    await vi.advanceTimersByTimeAsync(150);
    // Typed while the input is out: a word replaced.
    const before = Text.of(["abcd"]);
    queue.push(ChangeSet.of({ from: 0, to: 2, insert: "XYZ" }, 4), before);
    answer({ diagnostics: [], seq: 1, version: 2, applied: false, resync: "abc", joined: [], drafts: [{ at: 3, text: "d", deleted: "" }], message: foreign("changed") });
    await vi.advanceTimersByTimeAsync(0);
    expect(kept).toHaveLength(1);
    expect(kept[0].drafts).toEqual([{ at: 3, text: "d", deleted: "" }]);
    const typed = kept[0].typed;
    if (!typed) throw new Error("typed meanwhile");
    expect(typedDrafts(typed, Text.of(["XYZcd"]))).toEqual([{ at: 0, text: "XYZ", deleted: "ab" }]);
  });

  it("settle_is_incomplete_with_draft", async () => {
    const sent: InputDto[] = [];
    const queue = new InputQueue(3, 1, 1, async (input) => (sent.push(input), taken(input)), () => false);
    queue.setDrafts(1);
    expect(queue.holdsUntaken()).toBe(true);
    await expect(queue.settle()).rejects.toBeInstanceOf(NotTaken);
    // A draft never goes out by itself.
    await queue.flush(true);
    expect(sent).toEqual([]);
    queue.setDrafts(0);
    await expect(queue.settle()).resolves.toBeUndefined();
  });

  it("core_text_with_crlf_changes_only_what_differs", () => {
    const state = EditorState.create({ doc: "a\r\nb" });
    expect(external(state, "a\r\nbc")).toEqual({ changes: { from: 3, to: 3, insert: "c" } });
    expect(external(state, "a\r\nb")).toBeNull();
  });

  it("input_is_debounced_150ms", async () => {
    const sent: InputDto[] = [];
    let revision = 10;
    const queue = new InputQueue(
      3, 1,
      revision,
      async (input) => {
        sent.push(input);
        revision += 1;
        return { diagnostics: [], seq: input.seq, version: revision, applied: true, resync: null, joined: [], drafts: [], message: null } satisfies InputResult;
      },
      () => false,
    );
    queue.push(insert(3, 3, "d"), textOf(3));
    await vi.advanceTimersByTimeAsync(100);
    queue.push(insert(4, 4, "e"), textOf(4));
    await vi.advanceTimersByTimeAsync(149);
    expect(sent).toEqual([]);
    await vi.advanceTimersByTimeAsync(1);
    // One input with both keystrokes, based on the revision the editor had, numbered.
    expect(sent).toEqual([{ editor: 1, seq: 1, base: 10, edits: [{ from: 3, to: 3, text: "de" }] }]);
    expect(queue.base).toBe(11);
    queue.push(insert(5, 0, "x"), textOf(5));
    await vi.advanceTimersByTimeAsync(150);
    expect(sent[1]).toMatchObject({ seq: 2, base: 11 });
    expect(queue.busy()).toBe(false);
  });

  it("input_the_core_cannot_place_takes_the_core_text_and_says_so", async () => {
    const taken: [string, number][] = [];
    const reset: Message[] = [];
    const queue = new InputQueue(
      3, 1,
      1,
      async (input) => ({ diagnostics: [], seq: input.seq, version: 5, applied: false, resync: "core text", joined: [], drafts: [], message: foreign("changed") }),
      (text, revision) => (taken.push([text, revision]), false),
      { reset: (message) => reset.push(message) },
    );
    queue.push(insert(3, 0, "z"), textOf(3));
    await vi.advanceTimersByTimeAsync(150);
    expect(taken).toEqual([["core text", 5]]);
    expect(reset).toEqual([foreign("changed")]);
    expect(queue.base).toBe(5);
    expect(queue.holdsUntaken()).toBe(false);
  });

  it("structured_edit_updates_source_keeping_cursor", () => {
    const text = "Class: A\n    SubClassOf: B\n\nClass: C\n";
    const cursor = text.indexOf("Class: C") + 3;
    let state = EditorState.create({ doc: text, selection: EditorSelection.cursor(cursor) });
    // A command in the structured editor changed the line above the cursor.
    const next = text.replace("SubClassOf: B", "SubClassOf: B and D");
    const spec = external(state, next);
    expect(spec).not.toBeNull();
    state = state.update(spec ?? {}).state;
    expect(state.doc.toString()).toBe(next);
    expect(state.selection.main.head).toBe(cursor + " and D".length);
    const at = text.indexOf("SubClassOf: B") + "SubClassOf: B".length;
    expect(smallestChange(text, next)).toEqual({ from: at, to: at, insert: " and D" });
    expect(smallestChange("same", "same")).toBeNull();
  });

  it("edits are in positions of the text before them", () => {
    const changes = ChangeSet.of(
      [
        { from: 1, to: 2, insert: "X" },
        { from: 4, insert: "Y" },
      ],
      6,
    );
    expect(editsOf(changes)).toEqual([
      { from: 1, to: 2, text: "X" },
      { from: 4, to: 4, text: "Y" },
    ]);
  });
});

/** A queue over "abc" at revision 1 whose sends answer as `answer` says; what went out is in `sent`. */
function queueOf(answer: (input: InputDto) => Promise<InputResult>) {
  const sent: InputDto[] = [];
  const failed: unknown[] = [];
  const refused: { reason: string; ranges: Untaken[] }[] = [];
  let takes = 0;
  const resynced: string[] = [];
  const queue = new InputQueue(
    3, 1,
    1,
    (input) => (sent.push(input), answer(input)),
    (text) => (resynced.push(text), false),
    {
      failed: (err) => failed.push(err),
      refused: (result, ranges) => refused.push({ reason: result.message ? worded(result.message) : "", ranges }),
      taken: () => takes++,
    },
  );
  return { queue, sent, failed, refused, resynced, takes: () => takes };
}

const taken = (input: InputDto): Promise<InputResult> =>
  Promise.resolve({ diagnostics: [], seq: input.seq, version: input.base + 1, applied: true, resync: null, joined: [], drafts: [], message: null });

const refusing = (input: InputDto): Promise<InputResult> =>
  Promise.resolve({ diagnostics: [], seq: input.seq, version: input.base, applied: false, resync: null, joined: [], drafts: [], message: foreign("Unknown class") });

describe("source input the core refuses for what it says", () => {
  it("refused_input_stays_with_its_reason_and_goes_out_with_the_next_change", async () => {
    let refuse = true;
    const { queue, sent, refused, resynced, takes } = queueOf((input) => (refuse ? refusing(input) : taken(input)));
    queue.push(insert(3, 3, "d"), textOf(3));
    await vi.advanceTimersByTimeAsync(150);
    // The text stays the editor's, on the same base; the range typed is known, and nothing goes out by itself.
    expect(refused).toEqual([{ reason: "Unknown class", ranges: [{ from: 3, to: 4 }] }]);
    expect(resynced).toEqual([]);
    expect(queue.base).toBe(1);
    expect(queue.busy()).toBe(true);
    expect(queue.holdsUntaken()).toBe(true);
    await vi.advanceTimersByTimeAsync(1000);
    expect(sent).toHaveLength(1);
    // Corrected, all of it goes out in one and is taken.
    refuse = false;
    queue.push(insert(4, 4, "e"), textOf(4));
    await vi.advanceTimersByTimeAsync(150);
    expect(sent[1]).toMatchObject({ base: 1, edits: [{ from: 3, to: 3, text: "de" }] });
    expect(takes()).toBe(1);
    expect(queue.holdsUntaken()).toBe(false);
    expect(queue.busy()).toBe(false);
  });

  it("the_refused_range_is_in_the_text_the_editor_has_after_what_was_typed_meanwhile", async () => {
    const answer = { resolve: (_: InputResult) => {} };
    // Over U+FFFF and a line break: the ranges are the editor's own positions.
    const text = "\u{1F600}\nab";
    const { queue, refused } = queueOf(
      (input) => new Promise<InputResult>((resolve) => (answer.resolve = (r) => resolve({ ...r, seq: input.seq }))),
    );
    queue.push(insert(text.length, text.length, "X"), textOf(text.length));
    await vi.advanceTimersByTimeAsync(150);
    // Typed in front while the input is out.
    queue.push(insert(text.length + 1, 0, "\u{1F431}"), textOf(text.length + 1));
    answer.resolve({ diagnostics: [], seq: 0, version: 1, applied: false, resync: null, joined: [], drafts: [], message: foreign("No") });
    await vi.advanceTimersByTimeAsync(0);
    const after = text.length + 2;
    expect(refused[0].ranges).toEqual([{ from: after, to: after + 1 }]);
  });

  it("a_refused_deletion_is_marked_where_the_text_was", async () => {
    const { queue, refused } = queueOf(refusing);
    queue.push(ChangeSet.of({ from: 1, to: 2 }, 3), textOf(3));
    await vi.advanceTimersByTimeAsync(150);
    expect(refused[0].ranges).toEqual([{ from: 1, to: 1 }]);
  });

  it("settling_a_refused_input_tries_once_more_and_rejects_without_looping", async () => {
    const { queue, sent } = queueOf(refusing);
    queue.push(insert(3, 3, "d"), textOf(3));
    await vi.advanceTimersByTimeAsync(150);
    await expect(queue.settle()).rejects.toBeInstanceOf(NotTaken);
    expect(sent).toHaveLength(2);
    expect(queue.holdsUntaken()).toBe(true);
  });

  it("a_released_queue_says_when_what_it_held_was_not_taken", async () => {
    const { queue } = queueOf(refusing);
    queue.push(insert(3, 3, "d"), textOf(3));
    let arrived: boolean | null = null;
    queue.release((all) => (arrived = all));
    await vi.advanceTimersByTimeAsync(0);
    expect(arrived).toBe(false);
  });

  it("input_held_as_not_taken_counts_while_it_goes_out_again", async () => {
    const answer = { resolve: (_: InputResult) => {} };
    let n = 0;
    const { queue } = queueOf((input) =>
      ++n === 1 ? refusing(input) : new Promise<InputResult>((resolve) => (answer.resolve = (r) => resolve({ ...r, seq: input.seq }))),
    );
    queue.push(insert(3, 3, "d"), textOf(3));
    await vi.advanceTimersByTimeAsync(150);
    queue.push(insert(4, 4, "e"), textOf(4));
    await vi.advanceTimersByTimeAsync(150);
    expect(n).toBe(2);
    expect(queue.holdsUntaken()).toBe(true);
    answer.resolve({ diagnostics: [], seq: 0, version: 2, applied: true, resync: null, joined: [], drafts: [], message: null });
    await vi.advanceTimersByTimeAsync(0);
    expect(queue.holdsUntaken()).toBe(false);
  });
});

describe("source input that does not arrive", () => {
  it("changes_that_did_not_arrive_stay_and_go_out_with_the_next_change", async () => {
    let fail = true;
    const { queue, sent, failed } = queueOf((input) => (fail ? Promise.reject(new Error("transport")) : taken(input)));
    queue.push(insert(3, 3, "d"), textOf(3));
    await vi.advanceTimersByTimeAsync(150);
    // Not sent again by itself, and not lost: the queue is not done.
    expect(failed).toHaveLength(1);
    expect(queue.busy()).toBe(true);
    expect(queue.base).toBe(1);
    await vi.advanceTimersByTimeAsync(1000);
    expect(sent).toHaveLength(1);
    fail = false;
    queue.push(insert(4, 4, "e"), textOf(4));
    await vi.advanceTimersByTimeAsync(150);
    expect(sent[1]).toMatchObject({ base: 1, edits: [{ from: 3, to: 3, text: "de" }] });
    expect(queue.busy()).toBe(false);
    expect(queue.base).toBe(2);
  });

  it("what_was_typed_while_a_send_failed_goes_out_after_the_pause_with_it", async () => {
    const first = { reject: (_: unknown) => {} };
    let n = 0;
    const { queue, sent, failed } = queueOf((input) =>
      ++n === 1 ? new Promise<InputResult>((_, reject) => (first.reject = reject)) : taken(input),
    );
    queue.push(insert(3, 3, "d"), textOf(3));
    await vi.advanceTimersByTimeAsync(150);
    queue.push(insert(4, 4, "e"), textOf(4));
    await vi.advanceTimersByTimeAsync(150);
    first.reject(new Error("transport"));
    await vi.advanceTimersByTimeAsync(150);
    expect(failed).toHaveLength(1);
    expect(sent[1]).toMatchObject({ base: 1, edits: [{ from: 3, to: 3, text: "de" }] });
    expect(queue.busy()).toBe(false);
  });

  it("settling_tries_once_more_and_fails_without_losing_the_changes", async () => {
    const { queue, sent } = queueOf(() => Promise.reject(new Error("transport")));
    queue.push(insert(3, 3, "d"), textOf(3));
    await vi.advanceTimersByTimeAsync(150);
    await expect(queue.settle()).rejects.toThrow("transport");
    expect(sent).toHaveLength(2);
    expect(sent[1].edits).toEqual([{ from: 3, to: 3, text: "d" }]);
    expect(queue.busy()).toBe(true);
  });

  it("a_released_queue_sends_what_it_collected_at_once_and_says_when_it_is_done", async () => {
    const answer = { resolve: (_: InputResult) => {} };
    const { queue, sent, resynced } = queueOf(
      (input) =>
        new Promise<InputResult>((resolve) => {
          answer.resolve = (r) => resolve({ ...r, seq: input.seq });
        }),
    );
    queue.push(insert(3, 3, "d"), textOf(3));
    let done = false;
    queue.release(() => (done = true));
    await vi.advanceTimersByTimeAsync(0);
    expect(sent).toHaveLength(1);
    expect(done).toBe(false);
    // The core takes the editor's text back: no editor is there to take it.
    answer.resolve({ diagnostics: [], seq: 0, version: 9, applied: false, resync: "abc", joined: [], drafts: [], message: null });
    await vi.advanceTimersByTimeAsync(0);
    expect(done).toBe(true);
    expect(resynced).toEqual([]);
  });

  it("an_ended_queue_sends_nothing_more", async () => {
    const { queue, sent } = queueOf(taken);
    queue.push(insert(3, 3, "d"), textOf(3));
    queue.end();
    await vi.advanceTimersByTimeAsync(1000);
    await queue.settle();
    expect(sent).toEqual([]);
    expect(queue.busy()).toBe(false);
  });
});
