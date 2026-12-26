// Source input composes UTF-16 changes with a 150 ms debounce and at most one request in flight.
// External text uses one replacement between the common prefix and suffix to preserve selection.

import { ChangeSet, type EditorState, type Text } from "@codemirror/state";
import { Refused } from "../api/core";
import type { DraftDto, InputDto, InputResult, Message, TextEditDto } from "../api/bindings";
import { editorText } from "../text/lineBreaks";
import { foreign, msg } from "../i18n/i18n.svelte";

const DEBOUNCE = 150;

/** The edits of `changes`, in editor positions of the text before them (UTF-16, each line break one unit). */
export function editsOf(changes: ChangeSet): TextEditDto[] {
  const edits: TextEditDto[] = [];
  changes.iterChanges((fromA, toA, _fromB, _toB, inserted) => {
    edits.push({ from: fromA, to: toA, text: inserted.toString() });
  });
  return edits;
}

/** Whether position `at` of `text` is between the two units of one character. */
function splits(text: string, at: number): boolean {
  const high = text.charCodeAt(at - 1);
  const low = text.charCodeAt(at);
  return high >= 0xd800 && high <= 0xdbff && low >= 0xdc00 && low <= 0xdfff;
}

/** The smallest change from `old` to `next`: one replacement between the common prefix and suffix, of whole characters
 *  also where two of them share a surrogate. */
export function smallestChange(old: string, next: string): { from: number; to: number; insert: string } | null {
  if (old === next) return null;
  let start = 0;
  const max = Math.min(old.length, next.length);
  while (start < max && old.charCodeAt(start) === next.charCodeAt(start)) start++;
  if (splits(old, start) || splits(next, start)) start--;
  let end = 0;
  while (
    end < max - start &&
    old.charCodeAt(old.length - 1 - end) === next.charCodeAt(next.length - 1 - end)
  ) {
    end++;
  }
  if (splits(old, old.length - end) || splits(next, next.length - end)) end--;
  return { from: start, to: old.length - end, insert: next.slice(start, next.length - end) };
}

/** The transaction spec that turns the text of `state` into `next` as the smallest change; the selection maps. */
export function external(state: EditorState, next: string) {
  const change = smallestChange(state.doc.toString(), editorText(next));
  return change === null ? null : { changes: change };
}

/** What the editor keeps when it takes the core's text: the drafts the core returned (`null`: it placed nothing, the
 *  editor keeps its whole text as one) and what was typed meanwhile, which also becomes drafts, as the change that
 *  undoes it in the editor's text ([`typedDrafts`]). */
export type Kept = { drafts: DraftDto[] | null; typed: ChangeSet | null };

/** What was typed meanwhile as drafts in `text`, the editor's text after it: what was written where, with what it
 *  deleted. `undo` turns `text` back into the text before the typing, and so knows what was deleted. */
export function typedDrafts(undo: ChangeSet, text: Text): { at: number; text: string; deleted: string }[] {
  const out: { at: number; text: string; deleted: string }[] = [];
  undo.iterChanges((from, to, _fromB, _toB, deleted) => {
    out.push({ at: from, text: text.sliceString(from, to), deleted: deleted.toString() });
  });
  return out;
}

/** A range of the editor text (UTF-16) whose input the core did not take; empty where text was deleted. */
export type Untaken = { from: number; to: number };

/** `settle` ends with input the core did not take: it is still the editor's only. */
export class NotTaken extends Refused {
  constructor() {
    super(msg("source-not-taken"));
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
  /** The core took the input and joined line breaks at these positions ([`InputQueue.joinChange`]). */
  joined?: (positions: number[]) => void;
  /** The editor kept input as drafts when it took the core's text, for this reason. */
  kept?: (message: Message) => void;
  /** The core took the input, with all that was not taken before; what it returned as drafts stays. */
  taken?: () => void;
  /** The core's text replaced what was typed (it no longer fits the core's text), for `message`. */
  reset?: (message: Message) => void;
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
  /** The version of the text the next input is based on. */
  base: number;
  /** The ontology document the input is for. */
  readonly doc: number;
  /** The core's editor the input is for. */
  readonly editor: number;
  private seq = 0;
  private mark: object = {};
  /** Changes typed since the last input went out. */
  private pending: ChangeSet | null = null;
  /** What turns the editor's text back into the one before `pending`; `null` without `pending`. */
  private undo: ChangeSet | null = null;
  /** Changes that went out but were not taken (refused or not arrived): they stay, in front of what is typed later,
   *  and go out with the next change (not by themselves, which would be refused the same way again and again). */
  private notTaken: ChangeSet | null = null;
  /** The input in flight holds changes not taken before. */
  private resending = false;
  private timer: ReturnType<typeof setTimeout> | null = null;
  private flight: Promise<void> | null = null;
  /** No editor shows the text any more: what is collected still goes out, the core's text goes to nobody. */
  private released = false;
  /** The session ended: nothing goes out any more. */
  private over = false;
  /** The editor kept what was open as drafts ([`InputQueue.handOver`]). */
  private handedOver = false;
  /** How many `settle` calls send: what is typed meanwhile waits for them, not for the pause. */
  private settling = 0;

  /** The number of drafts the editor holds: typed input the core did not place, which never goes out by itself. */
  private drafts = 0;
  /** Input came back as drafts, or was typed meanwhile, after the editor went: nobody holds it, the release says so. */
  private lost = false;

  private send: (input: InputDto) => Promise<InputResult>;
  private resync: (text: string, version: number, kept: Kept) => boolean;
  private hooks: InputHooks;
  private delay: number;

  constructor(
    doc: number,
    editor: number,
    base: number,
    send: (input: InputDto) => Promise<InputResult>,
    /** Takes the core's text; whether the editor kept anything as drafts. */
    resync: (text: string, version: number, kept: Kept) => boolean,
    hooks: InputHooks = {},
  ) {
    this.doc = doc;
    this.editor = editor;
    this.send = send;
    this.resync = resync;
    this.hooks = hooks;
    this.delay = hooks.delay ?? DEBOUNCE;
    this.base = base;
  }

  /** Whether input is open: collected, in flight, or not taken. Until changes not taken go out again, the editor's
   *  text is not the core's: its colors and texts wait for that. */
  busy(): boolean {
    return this.pending !== null || this.flight !== null || this.notTaken !== null;
  }

  /** Whether the editor holds text the core did not take: it is in no model and no file. */
  holdsUntaken(): boolean {
    return this.notTaken !== null || this.resending || this.drafts > 0;
  }

  /** The editor holds `count` drafts now. */
  setDrafts(count: number) {
    this.drafts = count;
  }

  /** The editor is built anew and keeps all open input as drafts, which its next queue counts: this one sends and
   *  reports nothing more, not even for an input in flight. */
  handOver() {
    this.end();
    this.handedOver = true;
    this.resending = false;
    this.drafts = 0;
  }

  /** Changes identity on every local edit, including edits during the debounce. */
  get inputMark(): object {
    return this.mark;
  }

  /** Whether a collected edit or an in-flight command still needs an answer. */
  hasPending(): boolean {
    return this.pending !== null || this.flight !== null;
  }

  /** Where the place `from` to `to` of the core's text is in the editor's, which has the changes not taken as well.
   *  Only without pending input (`hasPending`). */
  inEditor(from: number, to: number): { from: number; to: number } {
    if (this.notTaken === null) return { from, to };
    const start = this.notTaken.mapPos(from, 1);
    return { from: start, to: Math.max(start, this.notTaken.mapPos(to, -1)) };
  }

  /** Where the place `at` of the editor's text is in the core's, the other way round. */
  inCore(at: number): number {
    return this.notTaken === null ? at : this.notTaken.invertedDesc.mapPos(at);
  }

  /** Whether a live queue has no local input left when its editor goes away. */
  drained(): boolean {
    return !this.over && !this.busy();
  }

  /** The number of the last input sent. */
  last(): number {
    return this.seq;
  }

  /** Takes changes the user made to `before`; they go out 150 ms after the last one. */
  push(changes: ChangeSet, before: Text) {
    if (this.over) return;
    this.mark = {};
    const undo = changes.invert(before);
    this.undo = this.pending === null || this.undo === null ? undo : undo.compose(this.undo);
    this.pending = this.pending === null ? changes : this.pending.compose(changes);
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
    this.undo = null;
    this.notTaken = null;
    this.resending = old !== null;
    this.seq += 1;
    const input: InputDto = { editor: this.editor, seq: this.seq, base: this.base, edits: editsOf(changes) };
    this.flight = (async () => {
      try {
        const result = await this.send(input);
        if (this.over) return;
        // Answered: what the hooks ask about held input counts from here on.
        this.resending = false;
        if (result.resync !== null) {
          // The text no longer fits the core's: the editor takes the core's. What it typed that is not in it, and
          // what was typed meanwhile, stays with it as drafts.
          const kept: Kept = { drafts: result.drafts, typed: this.undo };
          this.pending = null;
          this.undo = null;
          if (this.timer) clearTimeout(this.timer);
          this.timer = null;
          this.base = result.version;
          const keeps = this.released
            ? kept.drafts === null || kept.drafts.length > 0 || kept.typed !== null
            : this.resync(result.resync, result.version, kept);
          if (this.released && keeps) this.lost = true;
          if (result.applied) this.hooks.taken?.();
          const said = result.message ?? foreign("");
          if (keeps) this.hooks.kept?.(said);
          else this.hooks.reset?.(said);
        } else if (!result.applied) {
          // Refused for what it says: the base stays, the text stays the editor's.
          this.notTaken = changes;
          this.hooks.refused?.(result, rangesOf(changes, this.pending));
        } else {
          this.base = result.version;
          if (result.joined.length > 0 && !this.released) this.hooks.joined?.(result.joined);
          this.hooks.taken?.();
        }
      } catch (err) {
        if (this.over) return;
        this.resending = false;
        this.notTaken = changes;
        this.hooks.failed?.(err, rangesOf(changes, this.pending));
        // Typed meanwhile goes out after the pause, with it; while settling, right after.
        if (this.settling === 0 && this.pending !== null && this.timer === null) this.schedule();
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
    this.settling++;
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
      // Drafts never go out by themselves: what is settled is incomplete while there are any.
      if (!this.over && (this.drafts > 0 || this.lost)) throw new NotTaken();
    } finally {
      this.settling--;
    }
  }

  /** No editor shows the text any more: what was collected goes out at once; `done` once the core answered it, with
   *  whether it took all of it (the hooks said why not; an ended session took nothing). */
  release(done: (taken: boolean) => void) {
    this.released = true;
    void this.settle().then(
      () => done(!this.over || this.handedOver),
      () => done(false),
    );
  }

  /** The editor took a new text of the core at `version`. */
  rebase(version: number) {
    this.base = version;
  }

  /** End the queue after its session ends or its local edits are discarded. */
  end() {
    this.over = true;
    if (this.timer) clearTimeout(this.timer);
    this.timer = null;
    this.pending = null;
    this.undo = null;
    this.notTaken = null;
  }

  /** The core took the input and its text has one line break less at each of `positions` (editor positions of the
   *  text after the input, ascending), where it joined two into one `\r\n`: the change that makes the editor's text,
   *  now `length` long, follow; what was typed since moves past it. */
  joinChange(positions: readonly number[], length: number): ChangeSet {
    const before = this.pending ? this.pending.length : length;
    const join = ChangeSet.of(
      positions.map((at) => ({ from: at, to: at + 1 })),
      before,
    );
    if (!this.pending) return join;
    const now = join.map(this.pending);
    this.pending = this.pending.map(join);
    this.undo = this.undo?.map(now) ?? null;
    return now;
  }
}

/** What an editor held that the core did not take, while its page is built anew: the next editor of the tab takes it
 *  as drafts. Until then it counts as the tab's input, so that saving and closing see it. */
export class HeldInput {
  readonly inputMark: object = {};
  /** It is at no version of the core's text. */
  readonly base = 0;

  constructor(
    /** The ontology document the input is for. */
    readonly doc: number,
    /** The editor's text with its drafts. */
    readonly state: EditorState,
    /** Whether the text had input in it that the core did not answer or take. */
    readonly open: boolean,
  ) {}

  holdsUntaken(): boolean {
    return true;
  }

  hasPending(): boolean {
    return false;
  }

  drained(): boolean {
    return false;
  }

  /** Only the user can send it again. */
  async settle(): Promise<void> {
    throw new NotTaken();
  }

  end() {}
}
