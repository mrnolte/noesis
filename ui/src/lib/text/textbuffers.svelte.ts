// One UI-owned buffer per file and window, shared by its tabs. The core performs file I/O.
// Clean buffers reload disk changes silently; dirty buffers ask before overwriting.

import { commands, type AutoSave, type UnsavedText } from "../api/bindings";
import { call, CoreError } from "../api/core";

/** What the status bar says when a file does not open as text, by the core's error code. */
const CANNOT_OPEN: Record<string, string> = {
  NotUtf8: "Cannot Open: Not UTF-8 Text",
  Binary: "Cannot Open: Binary File",
  TooLarge: "Cannot Open: Larger than 20 MB",
  NotFound: "Cannot Open: File Not Found",
};

/** How often `saveAll` saves again what was typed while it saved. */
const ROUNDS = 8;

/** The text of one file. */
class TextBuffer {
  readonly path: string;
  /** The text in the tabs. */
  text = $state("");
  /** The text of the file as last read or written. */
  saved = $state("");
  /** The hash of the file as last read or written; `null` if the file is gone. */
  hash: string | null = $state(null);
  /** The file changed on disk while the text had changes of its own: saving asks first. */
  external = $state(false);
  /** The write under way, and the one save waiting behind it that every save asked meanwhile shares. */
  writing: { running: Promise<boolean>; next: Promise<boolean> | null; overwrite: boolean } | null = null;

  constructor(path: string) {
    this.path = path;
  }

  /** Whether the text has changes not saved. */
  get dirty(): boolean {
    return this.text !== this.saved;
  }
}

/** What the buffers need of their window. */
interface TextHost {
  /** A message in the status bar. */
  notify(notice: { kind: "info" | "warning"; text: string }): void;
  report(err: unknown): void;
  /** Saving found the file changed on disk: the user picks „Overwrite“ or „Reload“. */
  askConflict(path: string): void;
  /** A buffer's unsaved state changed: tabs show their dot, the app knows whether closing must ask. */
  changed(): void;
}

/** The folder of `path` (relative with `/`) as `FilesChanged` names it; `null` outside the project. */
export function folderOf(path: string): string | null {
  if (/^([a-zA-Z]:)?[\\/]/.test(path)) return null;
  const at = path.lastIndexOf("/");
  return at < 0 ? "" : path.slice(0, at);
}

/** The file name of `path`. */
export function fileName(path: string): string {
  return path.split(/[\\/]/).pop() ?? path;
}

export class TextBuffers {
  /** By path; reactive, so that tabs follow their buffer. */
  private buffers: Record<string, TextBuffer> = $state({});
  private host: TextHost;
  private idle: ReturnType<typeof setTimeout> | null = null;
  /** When the window saves by itself, as the core of the window has it. */
  autoSave: AutoSave = { mode: "OnFocusLoss" };

  constructor(host: TextHost) {
    this.host = host;
  }

  get(path: string): TextBuffer | undefined {
    return this.buffers[path];
  }

  /** The files with unsaved changes. */
  unsaved(): string[] {
    return Object.values(this.buffers)
      .filter((b) => b.dirty)
      .map((b) => b.path);
  }

  /** Loads `path` if it has no buffer yet; `false` if it does not open as text (the status bar says why, unless
   *  `quiet`). */
  async open(path: string, quiet = false): Promise<boolean> {
    if (this.buffers[path]) return true;
    try {
      const file = await call(commands.readFile(path));
      if (!this.buffers[path]) {
        const buffer = new TextBuffer(path);
        buffer.text = file.text;
        buffer.saved = file.text;
        buffer.hash = file.hash;
        this.buffers[path] = buffer;
      }
      return true;
    } catch (err) {
      // A transfer may have supplied the text before this older read failed.
      if (this.buffers[path]) return true;
      if (!quiet) {
        const code = err instanceof CoreError ? err.error.code : "";
        if (code in CANNOT_OPEN) this.host.notify({ kind: "warning", text: CANNOT_OPEN[code] });
        else this.host.report(err);
      }
      return false;
    }
  }

  /** A text that came with a tab from another window, with its unsaved changes. */
  seed(path: string, unsaved: UnsavedText) {
    const buffer = this.buffers[path] ?? new TextBuffer(path);
    buffer.text = unsaved.text;
    buffer.saved = unsaved.saved;
    buffer.hash = unsaved.hash;
    this.buffers[path] = buffer;
    this.host.changed();
  }

  /** Whether incoming text can be adopted: it would not replace a different local draft. */
  accepts(path: string, incoming: UnsavedText): boolean {
    return !this.holdsDraft(path) || this.get(path)?.text === incoming.text;
  }

  /** Adopts incoming text unless it would replace a different local draft; the same draft here stays as it is. */
  receive(path: string, incoming: UnsavedText): boolean {
    if (!this.accepts(path, incoming)) return false;
    if (!this.holdsDraft(path)) this.seed(path, incoming);
    return true;
  }

  private holdsDraft(path: string): boolean {
    const local = this.get(path);
    return local !== undefined && (local.dirty || local.writing !== null);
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
    if (buffer.dirty !== was) this.host.changed();
    this.scheduleIdle();
  }

  /** Saves `path`; `overwrite` writes over a change on disk („Overwrite“). `false` if it is not saved (yet). While a
   *  write of the file is under way, the save waits for it and then writes the text as it is then; saves asked
   *  meanwhile share that one write. It does not write when the text went meanwhile (closed without saving), nor
   *  after the write before it failed, unless it overwrites: that one said why already. */
  save(path: string, overwrite = false): Promise<boolean> {
    const buffer = this.buffers[path];
    if (!buffer) return Promise.resolve(true);
    const writing = buffer.writing;
    if (writing === null) return this.startWrite(buffer, overwrite);
    writing.overwrite ||= overwrite;
    writing.next ??= writing.running.then((saved) => {
      const gone = this.buffers[buffer.path] !== buffer;
      if (gone || (!saved && !writing.overwrite)) {
        if (buffer.writing === writing) buffer.writing = null;
        return gone || saved;
      }
      return this.startWrite(buffer, writing.overwrite);
    });
    return writing.next;
  }

  /** Writes `buffer` now, as the one write of it under way. */
  private startWrite(buffer: TextBuffer, overwrite: boolean): Promise<boolean> {
    const running = this.write(buffer, overwrite);
    const writing = { running, next: null, overwrite: false };
    buffer.writing = writing;
    // Registered before any waiting save: that one finds the write done and takes over.
    void running.finally(() => {
      if (buffer.writing === writing && writing.next === null) buffer.writing = null;
    });
    return running;
  }

  private async write(buffer: TextBuffer, overwrite: boolean): Promise<boolean> {
    const path = buffer.path;
    if (!buffer.dirty && !overwrite) return true;
    if (buffer.external && !overwrite) {
      this.host.askConflict(path);
      return false;
    }
    const text = buffer.text;
    try {
      // A file gone meanwhile is written anew.
      const hash = await call(commands.writeFile(path, text, overwrite ? null : buffer.hash));
      buffer.saved = text;
      buffer.hash = hash;
      buffer.external = false;
      this.host.changed();
      return true;
    } catch (err) {
      if (err instanceof CoreError && err.error.code === "Conflict") {
        buffer.external = true;
        this.host.askConflict(path);
      } else {
        this.host.report(err);
      }
      return false;
    }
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
    try {
      const file = await call(commands.readFile(path));
      buffer.text = file.text;
      buffer.saved = file.text;
      buffer.hash = file.hash;
      buffer.external = false;
      this.host.changed();
    } catch (err) {
      this.host.report(err);
    }
  }

  /** Files came, went or changed in `folders` of the project: buffers there take what is on disk, unless they
   *  have changes of their own; those ask when saved. A file that is gone keeps its tab; saving creates it anew. */
  async filesChanged(folders: string[]) {
    const touched = new Set(folders);
    const affected = Object.values(this.buffers).filter((b) => {
      const folder = folderOf(b.path);
      return folder !== null && touched.has(folder);
    });
    for (const buffer of affected) {
      try {
        const file = await call(commands.readFile(buffer.path));
        if (file.hash === buffer.hash) continue;
        if (buffer.dirty) {
          buffer.external = true;
        } else {
          buffer.text = file.text;
          buffer.saved = file.text;
          buffer.hash = file.hash;
          buffer.external = false;
        }
      } catch (err) {
        if (err instanceof CoreError && err.error.code === "NotFound") {
          // Saving writes it anew, without asking.
          buffer.hash = null;
          buffer.external = false;
        }
      }
    }
  }

  /** Forgets the text of `path`: its last tab closed. */
  release(path: string) {
    if (!this.buffers[path]) return;
    const was = this.buffers[path].dirty;
    delete this.buffers[path];
    if (was) this.host.changed();
  }

  /** Forgets every text: the project closed. */
  reset() {
    const was = this.unsaved().length > 0;
    this.buffers = {};
    if (this.idle) clearTimeout(this.idle);
    this.idle = null;
    if (was) this.host.changed();
  }

  /** The window lost the focus: with auto-save on focus loss, the texts are saved. */
  focusLost() {
    if (this.autoSave.mode === "OnFocusLoss") void this.saveQuietly();
  }

  /** With auto-save after a quiet time, saves once no text changed for that long. */
  private scheduleIdle() {
    if (this.autoSave.mode !== "AfterIdle") return;
    if (this.idle) clearTimeout(this.idle);
    this.idle = setTimeout(() => void this.saveQuietly(), this.autoSave.seconds * 1000);
  }

  /** Saves by itself: what changed on disk waits for a save asked for. */
  private async saveQuietly() {
    await Promise.all(this.unsaved().filter((path) => !this.buffers[path]?.external).map((path) => this.save(path)));
  }
}
