// One UI-owned buffer per file and window, shared by its tabs. The core performs file I/O.
// Unchanged buffers reload disk changes silently; those with changes of their own ask before overwriting. The text of
// a file that is gone counts as unsaved: it may be the last copy. Only a save asked for creates the file again.

import { commands, type FileVersionDto, type Message, type UnsavedText } from "../api/bindings";
import { call, CoreError } from "../api/core";
import { fileName, isAbsolute, parentOf } from "../paths";
import { Requests, type Ticket } from "../async/requests";
import { uiSettings } from "../settings.svelte";
import { msg } from "../i18n/i18n.svelte";

/** What the status bar says when a file does not open as text, by the core's error code. */
const CANNOT_OPEN = {
  NotUtf8: "text-not-utf8",
  Binary: "text-binary",
  TooLarge: "text-too-large",
  NotFound: "text-not-found",
} as const;

/** How long after it was said why a file did not open another try with the same outcome says nothing, in ms: the clicks
 *  of a double click each try it. */
const SAME_TRY = 1000;

/** How often `saveAll` saves again what was typed while it saved. */
const ROUNDS = 8;

/** The text of one file. */
class TextBuffer {
  readonly path: string;
  /** The text in the tabs. */
  text = $state("");
  /** Identity of the latest local edit, including edits while already dirty. */
  inputMark: object = {};
  readonly reads = new Requests();
  /** A newer disk read inherits the user's decision for this local edit only. */
  reloadMark: object | null = null;

  cancelReads() {
    this.reads.drop();
    this.reloadMark = null;
  }
  /** The text of the file as last read or written. */
  saved = $state("");
  /** The hash of the file as last read or written; `null` if the file is gone. */
  hash: string | null = $state(null);
  /** Noesis deleted the file, which Undo brings back: its text alone is nothing to save. */
  deletedHere = $state(false);
  /** What the file holds after it changed on disk while the text had changes of its own: saving asks first. */
  external: FileVersionDto | null = $state(null);
  /** The write under way, and the one save waiting behind it that every save asked meanwhile shares, with the version
   *  on disk the user agreed to overwrite. `quiet`: no one asked for the write under way; `asked`: someone asked for
   *  the waiting one. */
  writing = $state.raw<{
    running: Promise<boolean>;
    quiet: boolean;
    next: Promise<boolean> | null;
    asked: boolean;
    overwrite: FileVersionDto | null;
  } | null>(null);

  constructor(path: string) {
    this.path = path;
  }

  /** Whether the text has changes of its own. */
  get edited(): boolean {
    // Undo can return to the previous disk text while a different one is still being written.
    return this.writing !== null || this.text !== this.saved;
  }

  /** Whether the file is gone; one made again with other content is a conflict instead. */
  get gone(): boolean {
    return this.hash === null && this.external === null;
  }

  /** Whether closing would lose text: changes of its own, or that of a file deleted elsewhere. */
  get dirty(): boolean {
    return this.edited || (this.gone && !this.deletedHere);
  }

  /** The file holds `text` now, in the version `hash`. */
  synced(text: string, hash: string) {
    this.saved = text;
    this.hash = hash;
    this.deletedHere = false;
    this.external = null;
  }
}

/** What the buffers need of their window. */
interface TextHost {
  /** A message in the status bar. */
  notify(notice: { kind: "info" | "warning"; text: Message }): void;
  report(err: unknown): void;
  /** Saving found the file changed on disk, to what `disk` holds: the user picks „Overwrite“ (of that version) or
   *  „Reload“. */
  askConflict(path: string, disk: FileVersionDto): void;
  /** A buffer's unsaved state changed: tabs show their dot, the app knows whether closing must ask. */
  changed(): void;
  /** Whether a tab or the focus mode shows the file `path`. */
  shows(path: string): boolean;
}

/** The folder of `path` (relative with `/`) as `FilesChanged` names it; `null` outside the project. */
export function folderOf(path: string): string | null {
  return isAbsolute(path) ? null : parentOf(path);
}

export class TextBuffers {
  /** By path; reactive, so that tabs follow their buffer. */
  private buffers: Record<string, TextBuffer> = $state({});
  private host: TextHost;
  private stopIdle: (() => void) | null = null;
  /** The file that did not open last, why, and when that was said. */
  private refused: { path: string; code: string; at: number } | null = null;

  constructor(host: TextHost) {
    this.host = host;
  }

  get(path: string): TextBuffer | undefined {
    return this.buffers[path];
  }

  /** The files with a text. */
  paths(): string[] {
    return Object.keys(this.buffers);
  }

  /** The files with unsaved text. */
  unsaved(): string[] {
    return Object.values(this.buffers)
      .filter((b) => b.dirty)
      .map((b) => b.path);
  }

  /** Loads `path` if it has no buffer yet; `false` if it does not open as text (the status bar says why, unless
   *  `quiet`). */
  async open(path: string, quiet = false, ticket?: Ticket): Promise<boolean> {
    if (this.buffers[path]) return true;
    try {
      const file = await call(commands.readFile(path));
      // A cancelled navigation owns no buffer. It neither creates one nor releases a shared draft.
      if (ticket && !ticket.current) return false;
      if (!this.buffers[path]) {
        const buffer = new TextBuffer(path);
        buffer.text = file.text;
        buffer.synced(file.text, file.hash);
        this.buffers[path] = buffer;
      }
      return true;
    } catch (err) {
      if (ticket && !ticket.current) return false;
      // A transfer may have supplied the text before this older read failed.
      if (this.buffers[path]) return true;
      if (!quiet) {
        const code = err instanceof CoreError ? err.error.code : "";
        const now = performance.now();
        if (this.refused?.path === path && this.refused.code === code && now - this.refused.at < SAME_TRY) return false;
        this.refused = { path, code, at: now };
        const why = CANNOT_OPEN[code as keyof typeof CANNOT_OPEN];
        if (why) this.host.notify({ kind: "warning", text: msg(why, { file: fileName(path) }) });
        else this.host.report(err);
      }
      return false;
    }
  }

  /** A text that came with a tab from another window, with its unsaved changes. */
  seed(path: string, unsaved: UnsavedText) {
    const buffer = this.buffers[path] ?? new TextBuffer(path);
    buffer.cancelReads();
    buffer.text = unsaved.text;
    buffer.inputMark = {};
    buffer.saved = unsaved.saved;
    buffer.hash = unsaved.hash;
    buffer.deletedHere = false;
    this.buffers[path] = buffer;
    this.host.changed();
  }

  /** Whether incoming text can be adopted: it would not replace a different local draft. The unchanged text of a file
   *  that is gone is none if the incoming changes started from it. */
  accepts(path: string, incoming: UnsavedText): boolean {
    const local = this.get(path);
    return !local?.dirty || local.text === incoming.text || (!local.edited && local.text === incoming.saved);
  }

  /** Adopts incoming text unless it would replace a different local draft; the same draft here stays as it is. */
  receive(path: string, incoming: UnsavedText): boolean {
    if (!this.accepts(path, incoming)) return false;
    const local = this.get(path);
    if (!local?.dirty || local.text !== incoming.text) this.seed(path, incoming);
    return true;
  }

  /** The unsaved text of `path`, to go with a tab to another window. */
  unsavedOf(path: string): UnsavedText | null {
    const buffer = this.buffers[path];
    return buffer?.dirty ? { text: buffer.text, saved: buffer.saved, hash: buffer.hash } : null;
  }

  /** Typed in a tab of `path`. */
  edit(path: string, text: string) {
    const buffer = this.buffers[path];
    if (!buffer || buffer.text === text) return;
    const was = buffer.dirty;
    buffer.text = text;
    buffer.inputMark = {};
    if (buffer.dirty !== was) this.host.changed();
    this.scheduleIdle();
  }

  /** Saves `path`; `overwrite` writes over the version on disk the user agreed to („Overwrite“), not over a later
   *  one. `false` if it is not saved (yet). While a write of the file is under way, the save waits for it and then
   *  writes the text as it is then; saves asked meanwhile share that one write. It does not write when the text went
   *  meanwhile (closed without saving), nor after the write before it failed, unless it overwrites: that one said why
   *  already. A file that is gone is created again, but not by a `quiet` save, which no one asked for: that one leaves
   *  it to the next save asked for, also one waiting behind it. */
  save(path: string, overwrite: FileVersionDto | null = null, quiet = false): Promise<boolean> {
    const buffer = this.buffers[path];
    if (!buffer) return Promise.resolve(true);
    const writing = buffer.writing;
    if (writing === null) return this.startWrite(buffer, overwrite, quiet);
    writing.overwrite = overwrite ?? writing.overwrite;
    writing.asked ||= !quiet;
    writing.next ??= writing.running.then((saved) => {
      const closed = this.buffers[buffer.path] !== buffer;
      const left = writing.quiet && writing.asked && buffer.gone;
      if (closed || (!saved && !writing.overwrite && !left)) {
        if (buffer.writing === writing) this.finishWrite(buffer);
        return closed || saved;
      }
      return this.startWrite(buffer, writing.overwrite, !writing.asked);
    });
    return writing.next;
  }

  /** Writes `buffer` now, as the one write of it under way. */
  private startWrite(buffer: TextBuffer, overwrite: FileVersionDto | null, quiet: boolean): Promise<boolean> {
    const running = this.write(buffer, overwrite, quiet);
    const writing = { running, quiet, next: null, asked: false, overwrite: null };
    buffer.writing = writing;
    // Registered before any waiting save: that one finds the write done and takes over.
    void running.finally(() => {
      if (buffer.writing === writing && writing.next === null) this.finishWrite(buffer);
    });
    return running;
  }

  private finishWrite(buffer: TextBuffer) {
    buffer.writing = null;
    if (this.get(buffer.path) !== buffer) return;
    // Its last surface went while it had changes: those are saved now, nothing is left to keep it for.
    if (!buffer.dirty && !this.host.shows(buffer.path)) this.release(buffer.path);
    this.host.changed();
  }

  /** A transfer needs the hash of the last completed write as its save base. */
  async waitForWrites(path: string) {
    const buffer = this.get(path);
    while (buffer?.writing && this.get(path) === buffer) {
      await (buffer.writing.next ?? buffer.writing.running);
    }
  }

  private async write(buffer: TextBuffer, overwrite: FileVersionDto | null, quiet: boolean): Promise<boolean> {
    const path = buffer.path;
    if (buffer.text === buffer.saved && !buffer.gone && !overwrite) return true;
    if (buffer.gone && quiet) return false;
    if (buffer.external && !overwrite) {
      this.host.askConflict(path, buffer.external);
      return false;
    }
    const text = buffer.text;
    buffer.cancelReads();
    try {
      // The file as last read or written; one that is gone is written anew.
      const hash = await call(commands.writeFile(path, text, overwrite ?? { hash: buffer.hash }));
      buffer.cancelReads();
      buffer.synced(text, hash);
      return true;
    } catch (err) {
      if (this.get(path) !== buffer) return false;
      if (err instanceof CoreError && err.error.code === "Conflict" && err.error.disk?.hash === null) {
        // Deleted since it was read; its event is still to come.
        this.lost(buffer);
        return quiet ? false : this.write(buffer, null, quiet);
      }
      if (err instanceof CoreError && err.error.code === "Conflict" && err.error.disk) {
        this.conflicts(buffer, err.error.disk);
        this.host.askConflict(path, err.error.disk);
      } else {
        this.host.report(err);
      }
      return false;
    }
  }

  /** The file of `buffer` is not there any more. */
  private lost(buffer: TextBuffer) {
    buffer.hash = null;
    buffer.external = null;
    this.host.changed();
  }

  /** The file of `buffer` holds `disk` now, which is not what the text started from. */
  private conflicts(buffer: TextBuffer, disk: FileVersionDto) {
    buffer.external = disk;
    buffer.deletedHere = false;
    this.host.changed();
  }

  /** Noesis deleted the file `path`: its text alone no longer counts as unsaved. */
  deletedHere(path: string) {
    const buffer = this.buffers[path];
    if (!buffer) return;
    buffer.deletedHere = true;
    this.host.changed();
  }

  /** Saves every text with unsaved changes, also what is typed while it saves; `true` once none is left, `false` as
   *  soon as one is not saved. */
  async saveAll(): Promise<boolean> {
    // Bounded: typing on without end does not keep it going.
    for (let round = 0; round < ROUNDS; round++) {
      const unsaved = this.unsaved();
      if (unsaved.length === 0) return true;
      const results = await Promise.all(unsaved.map((path) => this.save(path)));
      if (!results.every(Boolean)) return false;
    }
    return this.unsaved().length === 0;
  }

  /** „Reload“: the text of the file on disk, the own changes go. */
  async reload(path: string) {
    const buffer = this.buffers[path];
    if (!buffer) return;
    buffer.reloadMark = buffer.inputMark;
    await this.readDisk(buffer, buffer.reads.next());
  }

  private async readDisk(buffer: TextBuffer, ticket: Ticket) {
    const path = buffer.path;
    const current = () => this.get(path) === buffer && ticket.current;
    if (!current()) return;
    try {
      const file = await call(commands.readFile(path));
      if (!current()) return;
      if (buffer.reloadMark !== null) {
        if (buffer.reloadMark !== buffer.inputMark || buffer.writing) {
          this.host.askConflict(path, { hash: file.hash });
          return;
        }
      } else {
        // Back as last read or written: no conflict left.
        if (file.hash === buffer.hash || (buffer.hash === null && file.text === buffer.saved)) {
          buffer.synced(buffer.saved, file.hash);
          this.host.changed();
          return;
        }
        if (buffer.edited) {
          this.conflicts(buffer, { hash: file.hash });
          return;
        }
      }
      buffer.text = file.text;
      buffer.synced(file.text, file.hash);
      this.host.changed();
    } catch (err) {
      if (!current()) return;
      if (err instanceof CoreError && err.error.code === "NotFound") this.lost(buffer);
      if (buffer.reloadMark !== null) this.host.report(err);
    } finally {
      if (current()) buffer.reloadMark = null;
    }
  }

  /** Files came, went or changed in `folders` of the project: buffers there and below (a folder that went is named by
   *  the one that held it) take what is on disk, unless they have changes of their own; those ask when saved. A file
   *  that is gone keeps its tab; saving creates it anew. */
  async filesChanged(folders: string[]) {
    const touched = new Set(folders);
    await this.readAgain((path) => {
      for (let folder = folderOf(path); folder !== null; folder = folder === "" ? null : folderOf(folder)) {
        if (touched.has(folder)) return true;
      }
      return false;
    });
  }

  /** Files outside the project may have changed: their buffers take what is on disk, as in `filesChanged`. */
  async outsideChanged() {
    await this.readAgain((path) => folderOf(path) === null);
  }

  private async readAgain(affects: (path: string) => boolean) {
    const affected = Object.values(this.buffers).filter((b) => affects(b.path));
    // Order reads by the event, even when a preceding file takes longer to read.
    const reads = affected.map((buffer) => ({ buffer, ticket: buffer.reads.next() }));
    for (const { buffer, ticket } of reads) await this.readDisk(buffer, ticket);
  }

  /** Forgets the text of `path`: its last tab closed. */
  release(path: string) {
    if (!this.buffers[path]) return;
    const was = this.buffers[path].dirty;
    delete this.buffers[path];
    if (this.unsaved().length === 0) this.cancelIdle();
    if (was) this.host.changed();
  }

  /** Forgets every text: the project closed. */
  reset() {
    const was = this.unsaved().length > 0;
    this.buffers = {};
    this.cancelIdle();
    if (was) this.host.changed();
  }

  /** The window lost the focus: with auto-save on focus loss, the texts are saved. Without the user's settings (they
   *  could not be read) nothing saves by itself. */
  focusLost() {
    if (uiSettings.current?.autoSave.onFocusLoss) void this.saveQuietly();
  }

  private cancelIdle() {
    this.stopIdle?.();
    this.stopIdle = null;
  }

  /** Follow changes to the delay only while a save is pending. Turning it off ends that edit's timer. */
  private scheduleIdle() {
    this.cancelIdle();
    if (uiSettings.current?.autoSave.afterIdle == null) return;
    const edited = Date.now();
    this.stopIdle = $effect.root(() => {
      $effect(() => {
        const seconds = uiSettings.current?.autoSave.afterIdle;
        if (seconds == null) {
          this.cancelIdle();
          return;
        }
        const timer = setTimeout(() => {
          if (uiSettings.current?.autoSave.afterIdle !== seconds) return;
          this.cancelIdle();
          void this.saveQuietly();
        }, Math.max(0, edited + seconds * 1000 - Date.now()));
        return () => clearTimeout(timer);
      });
    });
  }

  /** Saves by itself: what changed on disk waits for a save asked for. */
  private async saveQuietly() {
    await Promise.all(this.unsaved().filter((path) => !this.buffers[path]?.external).map((path) => this.save(path, null, true)));
  }
}
