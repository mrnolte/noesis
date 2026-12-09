// Source input composes UTF-16 changes with a 150 ms debounce and at most one request in flight.
// External text uses one replacement between the common prefix and suffix to preserve selection.

import { ChangeSet, type EditorState, type Text } from "@codemirror/state";
import type { InputDto, InputResult, TextEditDto } from "../api/bindings";

const DEBOUNCE = 150;

/** The edits of `changes`, in positions of the text before them (UTF-16, as JavaScript strings count). */
export function editsOf(changes: ChangeSet): TextEditDto[] {
  const edits: TextEditDto[] = [];
  changes.iterChanges((fromA, toA, _fromB, _toB, inserted) => {
    edits.push({ from: fromA, to: toA, text: inserted.toString() });
  });
  return edits;
}

/** The smallest change from `old` to `next`: one replacement between the common prefix and suffix. */
export function smallestChange(old: string, next: string): { from: number; to: number; insert: string } | null {
  if (old === next) return null;
  let start = 0;
  const max = Math.min(old.length, next.length);
  while (start < max && old.charCodeAt(start) === next.charCodeAt(start)) start++;
  let end = 0;
  while (
    end < max - start &&
    old.charCodeAt(old.length - 1 - end) === next.charCodeAt(next.length - 1 - end)
  ) {
    end++;
  }
  return { from: start, to: old.length - end, insert: next.slice(start, next.length - end) };
}

/** The transaction spec that turns the text of `state` into `next` as the smallest change; the selection maps. */
export function external(state: EditorState, next: string) {
  const change = smallestChange(state.doc.toString(), next);
  return change === null ? null : { changes: change };
}

/** A range of the editor text (UTF-16) whose input the core did not take; empty where text was deleted. */
export type Untaken = { from: number; to: number };

/** `settle` ends with input the core did not take: it is still the editor's only. */
export class NotTaken extends Error {
  constructor() {
    super("Input Not Taken");
  }
}

/** What the queue says to its editor. Ranges are in the editor text after everything pushed so far. */
interface InputHooks {
  /** The editor must remain mounted while a local change has no final answer. */
  busyChanged?: (busy: boolean) => void;
  /** The pause before input goes out, in milliseconds. */
  delay?: number;
  /** The input did not arrive (transport): it stays as not taken. */
  failed?: (err: unknown, ranges: Untaken[]) => void;
  /** The core refused the input for what it says: it stays as not taken. */
  refused?: (result: InputResult, ranges: Untaken[]) => void;
  /** The core took the input, with all that was not taken before. */
  taken?: () => void;
  /** The core's text replaced what was typed (it no longer fits the core's text), for `message`. */
  reset?: (message: string) => void;
}

/** The ranges `changes` wrote, in the text after them and then after `later`. */
function rangesOf(changes: ChangeSet, later: ChangeSet | null): Untaken[] {
  const ranges: Untaken[] = [];
  changes.iterChanges((_fromA, _toA, fromB, toB) => {
    if (later === null) {
      ranges.push({ from: fromB, to: toB });
      return;
    }
    const from = later.mapPos(fromB, 1);
    ranges.push({ from, to: Math.max(from, later.mapPos(toB, -1)) });
  });
  return ranges;
}

export class InputQueue {
  /** The revision of the text the next input is based on. */
  base: number;
  /** The ontology document the input is for. */
  readonly doc: number;
  private seq = 0;
  private mark: object = {};
  /** Changes typed since the last input went out. */
  private pending: ChangeSet | null = null;
  /** Changes that went out but were not taken (refused or not arrived): they stay, in front of what is typed later,
   *  and go out with the next change (not by themselves, which would be refused the same way again and again). */
  private notTaken: ChangeSet | null = null;
  /** The input in flight holds changes not taken before. */
  private resending = false;
  private length: number;
  private timer: ReturnType<typeof setTimeout> | null = null;
  private flight: Promise<void> | null = null;
  /** No editor shows the text any more: what is collected still goes out, the core's text goes to nobody. */
  private released = false;
  /** The session ended: nothing goes out any more. */
  private over = false;
  /** `settle` sends: what is typed meanwhile waits for it, not for the pause. */
  private settling = false;

  private send: (input: InputDto) => Promise<InputResult>;
  private resync: (text: string, revision: number) => void;
  private hooks: InputHooks;
  private delay: number;

  constructor(
    doc: number,
    base: number,
    text: Text | string,
    send: (input: InputDto) => Promise<InputResult>,
    resync: (text: string, revision: number) => void,
    hooks: InputHooks = {},
  ) {
    this.doc = doc;
    this.send = send;
    this.resync = resync;
    this.hooks = hooks;
    this.delay = hooks.delay ?? DEBOUNCE;
    this.base = base;
    this.length = typeof text === "string" ? text.length : text.length;
  }

  /** Whether input is open: collected, in flight, or not taken. Until changes not taken go out again, the editor's
   *  text is not the core's: its colors and texts wait for that. */
  busy(): boolean {
    return this.pending !== null || this.flight !== null || this.notTaken !== null;
  }

  /** Whether the editor holds text the core did not take: it is in no model and no file. */
  holdsUntaken(): boolean {
    return this.notTaken !== null || this.resending;
  }

  /** Changes identity on every local edit, including edits during the debounce. */
  get inputMark(): object {
    return this.mark;
  }

  /** Whether a collected edit or an in-flight command still needs an answer. */
  hasPending(): boolean {
    return this.pending !== null || this.flight !== null;
  }

  /** Whether a live queue has no local input left when its editor goes away. */
  drained(): boolean {
    return !this.over && !this.busy();
  }

  /** The number of the last input sent. */
  last(): number {
    return this.seq;
  }

  /** Takes changes the user made; they go out 150 ms after the last one. */
  push(changes: ChangeSet) {
    if (this.over) return;
    this.mark = {};
    this.pending = this.pending === null ? changes : this.pending.compose(changes);
    this.length = changes.newLength;
    this.hooks.busyChanged?.(true);
    this.schedule();
  }

  /** Sends what was collected after the pause. */
  private schedule() {
    if (this.timer) clearTimeout(this.timer);
    this.timer = setTimeout(() => {
      this.timer = null;
      // A failure is said by `failed`; the changes stay.
      this.flush().catch(() => {});
    }, this.delay);
  }

  /** Sends what was collected, unless an input is in flight; then it goes when that one is answered. `again` also
   *  sends changes not taken before when nothing new was typed. Rejects when the input does not arrive. */
  async flush(again = false): Promise<void> {
    if (this.over || this.flight) return;
    const fresh = this.pending;
    const old = this.notTaken;
    if (fresh === null && (old === null || !again)) return;
    const changes = old === null ? (fresh as ChangeSet) : fresh === null ? old : old.compose(fresh);
    this.pending = null;
    this.notTaken = null;
    this.resending = old !== null;
    this.seq += 1;
    const input: InputDto = { doc: this.doc, seq: this.seq, base: this.base, edits: editsOf(changes) };
    this.flight = (async () => {
      try {
        const result = await this.send(input);
        if (this.over) return;
        // Answered: what the hooks ask about held input counts from here on.
        this.resending = false;
        if (result.resync !== null) {
          // The text no longer fits the core's: the editor takes the core's; what was typed meanwhile is gone.
          this.pending = null;
          if (this.timer) clearTimeout(this.timer);
          this.timer = null;
          this.base = result.revision;
          if (!this.released) this.resync(result.resync, result.revision);
          this.hooks.reset?.(result.message ?? "");
        } else if (!result.applied) {
          // Refused for what it says: the base stays, the text stays the editor's.
          this.notTaken = changes;
          this.hooks.refused?.(result, rangesOf(changes, this.pending));
        } else {
          this.base = result.revision;
          this.hooks.taken?.();
        }
      } catch (err) {
        if (this.over) return;
        this.resending = false;
        this.notTaken = changes;
        this.hooks.failed?.(err, rangesOf(changes, this.pending));
        // Typed meanwhile goes out after the pause, with it; while settling, right after.
        if (!this.settling && this.pending !== null && this.timer === null) this.schedule();
        throw err;
      } finally {
        this.resending = false;
        this.flight = null;
        if (!this.over) this.hooks.busyChanged?.(this.busy());
      }
    })();
    await this.flight;
    if (this.pending !== null && this.timer === null) await this.flush();
  }

  /** Waits for collected input now. Saving and release also retry refused edits. A leave check
   *  uses `retryUntaken = false` to leave a refused edit in place until the user decides. */
  async settle(retryUntaken = true): Promise<void> {
    if (this.timer) clearTimeout(this.timer);
    this.timer = null;
    this.settling = true;
    try {
      while (!this.over && this.busy()) {
        if (this.flight) {
          await this.flight.catch(() => {});
          continue;
        }
        if (!retryUntaken && this.pending === null) return;
        await this.flush(retryUntaken);
        if (this.notTaken !== null) throw new NotTaken();
      }
    } finally {
      this.settling = false;
    }
  }

  /** No editor shows the text any more: what was collected goes out at once; `done` once the core answered it, with
   *  whether it took all of it (the hooks said why not; an ended session took nothing). */
  release(done: (taken: boolean) => void) {
    this.released = true;
    void this.settle().then(
      () => done(!this.over),
      () => done(false),
    );
  }

  /** The editor took a new text of the core at `revision`. */
  rebase(revision: number, length: number) {
    this.base = revision;
    this.length = length;
  }

  /** End the queue after its session ends or its local edits are discarded. */
  end() {
    this.over = true;
    if (this.timer) clearTimeout(this.timer);
    this.timer = null;
    this.pending = null;
    this.notTaken = null;
  }

  /** The length of the editor text after the collected changes. */
  textLength(): number {
    return this.length;
  }
}
