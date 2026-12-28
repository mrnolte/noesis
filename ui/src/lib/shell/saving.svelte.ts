// Save confirmations and failure dialogs.
// The core owns document saves; Save All also saves this window's local text buffers.

import { type CloseAnswer, type CloseRequestedEvent, commands, type DiskChange, type ExternallyChanged, type FileVersionDto, type MergedDocument, type MergeLoss, type SaveErrorDto, type SaveReport } from "../api/bindings";
import { call } from "../api/core";
import { holdPage } from "./modal";
import type { ProjectSession, SourceInput } from "./session.svelte";
import type { Workspace } from "./workspace.svelte";
import { msg } from "../i18n/i18n.svelte";

/** How long closing waits at most for the state of the window to be kept, in ms. */
const KEEP_MS = 1000;

/** A question or notice about saving; one shows at a time, the rest wait. */
type SaveDialog =
  /** Files of documents with unsaved changes changed on disk (or, `deleted`, are gone), each in the version on disk
   *  the question is about; `saving`: the documents a save found so, which „Keep Mine“ saves at once. */
  | { type: "external"; deleted: boolean; changes: DiskChange[]; saving: number[] }
  /** Saving rewrites files in a new layout: asked once per document, the core remembers the answer. */
  | { type: "rewrite"; docs: number[] }
  /** Documents that could not be saved (or merged), with the reasons; Retry does the same again. */
  | { type: "failed"; errors: Pick<SaveErrorDto, "doc" | "message">[]; merging?: boolean }
  /** Merging would lose text of the documents that no axiom holds: „Merge Anyway“ agrees to exactly this. */
  | { type: "mergeLoses"; losses: MergeLoss[] }
  /** A merge kept the user's version where the file changed the same parts, or left the values of both. */
  | { type: "merged"; merged: MergedDocument[] }
  /** Unsaved changes before closing, of documents and text files (also of other windows of the project), asked for
   *  the app's attempt to close `attempt`; dismissed, the answer is „Cancel“. `lost`: read-only ontologies whose files
   *  are gone, which go with the window and cannot be saved. */
  | { type: "unsaved"; attempt: number; docs: number[]; lost: number[]; files: string[]; subject: string }
  /** The text file changed on disk since it was read, to what `disk` holds, and the tab has changes of its own:
   *  „Overwrite“ (of that version) or „Reload“. */
  | { type: "textConflict"; path: string; disk: FileVersionDto }
  /** The last tab of a text file with unsaved changes, or of the ontology `doc` whose file is gone, closes: save
   *  first, or not; Cancel keeps it open. */
  | { type: "closeText"; path: string; doc?: number; proceed: (save: boolean) => Promise<void>; cancel?: () => void }
  /** Leaving one or more source editors would discard local input. */
  | { type: "closeUntaken"; docs: number[]; action: SourceLeaveAction; proceed: () => void; cancel: () => void };

export type SourceLeaveAction = "Close" | "Switch" | "Move" | "Split";

/** The dialog `dialog` closes without an answer: what waits for one hears „Cancel“. */
function cancelled(dialog: SaveDialog) {
  if (dialog.type === "unsaved") answerClose(dialog.attempt, "Cancel");
  if (dialog.type === "closeUntaken" || dialog.type === "closeText") dialog.cancel?.();
}

// Only edit identities cross the bridge. Old drafts and buffers can be collected.
const versions = new WeakMap<object, number>();
let lastVersion = 0;

function versionOf(mark: object): number {
  const known = versions.get(mark);
  if (known !== undefined) return known;
  versions.set(mark, ++lastVersion);
  return lastVersion;
}

export class Saving {
  dialog: SaveDialog | null = $state(null);
  /** The saves under way; several can run at once. */
  private running = $state(0);
  private waiting: SaveDialog[] = [];
  /** The attempts to close for which the text is being saved without asking; asked again, it is not saved twice. */
  private savingFor = new Set<number>();
  private ws: Workspace;
  /** The project it saves; after it ended, answers that come late go nowhere. */
  private session: ProjectSession;

  constructor(ws: Workspace, session: ProjectSession) {
    this.ws = ws;
    this.session = session;
  }

  /** Whether a save is under way. */
  get busy(): boolean {
    return this.running > 0;
  }

  /** Reports `err` while the project is still the window's. */
  private report(err: unknown) {
    if (this.session.alive) this.ws.report(err);
  }

  /** Shows `dialog`, or queues it behind the one showing. */
  show(dialog: SaveDialog) {
    if (this.dialog === null) this.dialog = dialog;
    else this.waiting.push(dialog);
  }

  /** Files of documents with unsaved changes changed on disk, to the versions `changes` name; `saving`: the
   *  documents a save found so. Each document is asked about once, in the version seen last. A question showing
   *  never takes in another document: the answer the user is about to give was not for it. It follows a change of
   *  its only document; a document of a question about several leaves it and is asked about on its own. */
  private changedOnDisk(changes: DiskChange[], saving: number[]) {
    const fresh: DiskChange[] = [];
    for (const change of changes) {
      const asked = this.externals().find((d) => d.changes.some((c) => sameChange(c, change)));
      if (asked) {
        if (saving.includes(change.doc)) this.replace(asked, { ...asked, saving: union(asked.saving, [change.doc]) });
        continue;
      }
      const open = this.dialog;
      if (open?.type === "external" && open.changes.length === 1 && open.changes[0].doc === change.doc) {
        const keep = open.saving.includes(change.doc) || saving.includes(change.doc);
        this.dialog = { type: "external", deleted: deleted(change), changes: [change], saving: keep ? [change.doc] : [] };
        continue;
      }
      this.withoutDocs([change.doc]);
      fresh.push(change);
    }
    for (const gone of [false, true]) {
      const group = fresh.filter((c) => deleted(c) === gone);
      if (group.length === 0) continue;
      const docs = group.map((c) => c.doc);
      const joins = this.waiting.find((d) => d.type === "external" && d.deleted === gone);
      if (joins?.type === "external") {
        this.replace(joins, { ...joins, changes: [...joins.changes, ...group], saving: union(joins.saving, docs.filter((d) => saving.includes(d))) });
      } else {
        this.show({ type: "external", deleted: gone, changes: group, saving: docs.filter((d) => saving.includes(d)) });
      }
    }
  }

  /** The questions about files changed on disk, showing and waiting. */
  private externals(): Extract<SaveDialog, { type: "external" }>[] {
    return [this.dialog, ...this.waiting].filter((d): d is Extract<SaveDialog, { type: "external" }> => d?.type === "external");
  }

  /** The versions on disk asked about now, showing and waiting. */
  private asked(): DiskChange[] {
    return this.externals().flatMap((d) => d.changes);
  }

  private replace(old: SaveDialog, next: SaveDialog) {
    if (this.dialog === old) this.dialog = next;
    else this.waiting = this.waiting.map((d) => (d === old ? next : d));
  }

  /** Takes `docs` out of the questions about files changed on disk, also the one showing; one left without a document
   *  goes. */
  private withoutDocs(docs: number[], only: (change: DiskChange) => boolean = () => true) {
    const leaves = (c: DiskChange) => docs.includes(c.doc) && only(c);
    for (const dialog of this.externals()) {
      if (!dialog.changes.some(leaves)) continue;
      const changes = dialog.changes.filter((c) => !leaves(c));
      if (changes.length > 0) {
        const kept = new Set(changes.map((c) => c.doc));
        this.replace(dialog, { ...dialog, changes, saving: dialog.saving.filter((d) => kept.has(d)) });
      } else if (this.dialog === dialog) {
        this.next();
      } else {
        this.waiting = this.waiting.filter((d) => d !== dialog);
      }
    }
  }

  /** Closes the dialog showing; the next one waiting comes. A question about closing answers „Cancel“. */
  dismiss() {
    const dialog = this.dialog;
    this.next();
    if (dialog) cancelled(dialog);
  }

  /** The next dialog waiting comes. */
  private next() {
    this.dialog = this.waiting.shift() ?? null;
  }

  /** Forgets every dialog: the project closed. A question about closing answers „Cancel“: the app waits for it. */
  reset() {
    const dialogs = [this.dialog, ...this.waiting];
    this.waiting = [];
    this.dialog = null;
    for (const dialog of dialogs) if (dialog) cancelled(dialog);
  }

  /** Saves every document and text file with unsaved changes (Ctrl+S); `true` if nothing is left unsaved. */
  async saveAll(): Promise<boolean> {
    const [docs, texts] = await Promise.all([
      this.run(() => call(commands.saveAll({ allowRewrite: false })), null),
      this.session.texts.saveAll(),
    ]);
    return docs && texts && this.nothingTyped();
  }

  /** Whether no typed input is left that the core did not take; says so otherwise. */
  private nothingTyped(): boolean {
    const inputs = [...this.session.inputs];
    return !this.warnUntaken(inputs.filter((input) => input.holdsUntaken())) &&
      !inputs.some((input) => input.hasPending());
  }

  /** Saves `docs`; with `allowRewrite` after the user agreed to a new layout. */
  async save(docs: number[], allowRewrite = false): Promise<boolean> {
    return this.run(() => call(commands.save(docs, { allowRewrite })), docs);
  }

  /** Saves `docs` (all with `null`) with what was just typed in their source editors; `false` also when typed text is
   *  left that the core did not take: it is in no model, so no file gets it. */
  private async run(save: () => Promise<SaveReport>, docs: number[] | null): Promise<boolean> {
    this.running++;
    try {
      const result = await this.session.settle({ docs, retry: true });
      // The project closed while its input went out: the core has another one now, which this save is not for.
      if (!this.session.alive) return false;
      const saved = this.handle(await save(), true);
      return !this.warnUntaken(result.drafts) && result.complete && saved;
    } catch (err) {
      this.report(err);
      return false;
    } finally {
      this.running--;
    }
  }

  /** Asks about what a save left unsaved; `true` if nothing. */
  handle(report: SaveReport, saving: boolean): boolean {
    // The project is no longer the window's: nothing of it to ask about.
    if (!this.session.alive) return report.failed.length === 0;
    const external = report.failed.filter((e) => e.code === "ExternallyChanged" || e.code === "ExternallyDeleted");
    const rewrite = report.failed.filter((e) => e.code === "RewriteNeedsConfirmation");
    const other = report.failed.filter((e) => !external.includes(e) && !rewrite.includes(e));
    if (external.length > 0) {
      const changes = external.flatMap((e) => (e.disk ? [{ doc: e.doc, disk: e.disk }] : []));
      const docs = changes.map((c) => c.doc);
      this.session.externallyChanged = union(this.session.externallyChanged, docs);
      this.changedOnDisk(changes, saving ? docs : []);
    }
    if (rewrite.length > 0) this.show({ type: "rewrite", docs: rewrite.map((e) => e.doc) });
    if (other.length > 0) this.show({ type: "failed", errors: other });
    return report.failed.length === 0;
  }

  /** Auto-save confirmations open dialogs; other failures become notices with a details action. */
  autoSaveFailed(report: SaveReport) {
    const other = report.failed.filter(
      (e) => !["ExternallyChanged", "ExternallyDeleted", "RewriteNeedsConfirmation"].includes(e.code),
    );
    this.handle({ ...report, failed: report.failed.filter((e) => !other.includes(e)) }, false);
    if (other.length === 0) return;
    const files = other.map((e) => this.ws.fileName(e.doc)).join(", ");
    this.ws.notify({
      kind: "warning",
      reported: true,
      text: msg("save-auto-failed", { files }),
      action: () => this.show({ type: "failed", errors: other }),
    });
  }

  /** The core reports files changed on disk while their documents have unsaved changes, and the versions nothing is
   *  left to ask about; a question about another version of the same file stays. */
  externally(event: ExternallyChanged) {
    this.changedOnDisk(event.changed, []);
    if (event.resolved.length > 0) this.settled(event.resolved.map((c) => c.doc), event.resolved);
  }

  /** „Take External Changes and Discard Mine“. */
  async takeExternal(docs: number[]) {
    const seen = this.asked();
    this.dismiss();
    try {
      await call(commands.reloadDocuments(docs, true));
      this.settled(docs, seen);
    } catch (err) {
      this.report(err);
    }
  }

  /** „Keep Mine“: the next save overwrites the files in the versions asked about; at once those a save found so. A
   *  file changed again meanwhile is asked about again. */
  async keepMine(changes: DiskChange[], save: number[]) {
    this.dismiss();
    try {
      await call(commands.keepMine(changes));
      this.settled(changes.map((c) => c.doc), changes);
      const asked = new Set(this.asked().map((c) => c.doc));
      const now = save.filter((doc) => !asked.has(doc));
      if (now.length > 0) await this.save(now);
    } catch (err) {
      this.report(err);
    }
  }

  /** Saves the ontology `doc`, whose file is gone, into a new file, as the user just agreed: nothing more is asked,
   *  unless a file is there again. */
  async saveGone(doc: number): Promise<boolean> {
    const gone = [{ doc, disk: { hash: null } }];
    try {
      await call(commands.keepMine(gone));
      this.settled([doc], gone);
    } catch (err) {
      this.report(err);
      return false;
    }
    return this.save([doc]);
  }

  /** „Merge“: the file with the changes of the document. Where there can be only one version (the annotations of an
   *  axiom, a prefix), the user's stays; a label both replaced is there twice afterwards, and the user is told.
   *  What was just typed goes along: a document with typed text the core did not take is not merged. `agreed`: the
   *  text the user agreed to lose; other text that would go is asked about. A document that was not merged stays to be
   *  decided about. */
  async merge(docs: number[], agreed: MergeLoss[] = []) {
    const seen = this.asked();
    this.dismiss();
    try {
      await this.session.settle({ docs, retry: true });
      if (!this.session.alive) return;
      const typed = new Set([...this.session.inputs].filter((input) => input.holdsUntaken() || input.hasPending()).map((input) => input.doc));
      const untaken = docs.filter((doc) => typed.has(doc));
      const ready = docs.filter((doc) => !typed.has(doc));
      const report = ready.length > 0 ? await call(commands.mergeExternal(ready, agreed)) : { merged: [], failed: [], losses: [] };
      const errors = [...report.failed, ...untaken.map((doc) => ({ doc, message: msg("merge-input-untaken") }))];
      this.settled(report.merged.map((m) => m.doc), seen);
      const merged = report.merged.filter((m) => m.conflicts > 0 || m.both.length > 0);
      if (merged.length > 0) this.show({ type: "merged", merged });
      if (report.losses.length > 0) this.show({ type: "mergeLoses", losses: report.losses });
      if (errors.length > 0) this.show({ type: "failed", errors, merging: true });
    } catch (err) {
      this.report(err);
    }
  }

  /** „Retry“ of a save that failed. */
  async saveAgain(docs: number[]) {
    this.dismiss();
    await this.save(docs);
  }

  /** „Reformat and Save“. */
  async confirmRewrite(docs: number[]) {
    this.dismiss();
    await this.save(docs, true);
  }

  /** „Overwrite“: the text goes to the file in the version the question was about; a later change asks again. */
  async overwrite(path: string, disk: FileVersionDto) {
    this.dismiss();
    await this.session.texts.save(path, disk);
  }

  /** „Reload“: the text of the file on disk, the own changes go. */
  async reloadText(path: string) {
    this.dismiss();
    await this.session.texts.reload(path);
  }

  /** „Close and Discard“ for a source tab with text the core did not take. */
  answerCloseUntaken() {
    const dialog = this.dialog;
    if (dialog?.type !== "closeUntaken") return;
    this.next();
    dialog.proceed();
  }

  /** Answers the question before the last tab of a file closes. */
  async answerCloseText(save: boolean) {
    const dialog = this.dialog;
    if (dialog?.type !== "closeText") return;
    this.next();
    await dialog.proceed(save);
  }

  /** Saves what the question before closing names: `docs`, the documents with typed input of this window, and its text
   *  files; `true` if nothing of it is left unsaved. What else the project holds unsaved is not for this answer. */
  private async saveNamed(docs: number[]): Promise<boolean> {
    const typed = [...this.session.inputs].filter((input) => input.holdsUntaken() || input.hasPending());
    const named = union(docs, typed.map((input) => input.doc));
    const [saved, texts] = await Promise.all([
      named.length === 0 || this.save(named),
      this.session.texts.saveAll(),
    ]);
    return saved && texts && this.nothingTyped();
  }

  /** Answers the question about unsaved changes: save them first, or not. A failed save keeps the window open. */
  async answerUnsaved(save: boolean) {
    const dialog = this.dialog;
    if (dialog?.type !== "unsaved") return;
    this.next();
    const saved = save && (await this.saveNamed(dialog.docs));
    answerClose(dialog.attempt, !save ? "Discard" : saved ? "Save" : "Cancel");
  }

  /** The app asks whether the window may close: about its unsaved changes and those it names of other windows, or
   *  (`ask` false, another window asked) it saves its text without asking, and keeps the window open while typed
   *  input is left that the core did not take. */
  closeRequested(request: CloseRequestedEvent) {
    if (!request.ask) {
      if (this.savingFor.has(request.attempt)) return;
      this.savingFor.add(request.attempt);
      void this.saveWithoutAsking().then((saved) => {
        this.savingFor.delete(request.attempt);
        answerClose(request.attempt, saved ? "Save" : "Cancel");
      });
      return;
    }
    // Asked again (another close while the question waits): it shows already.
    if ([this.dialog, ...this.waiting].some((d) => d?.type === "unsaved" && d.attempt === request.attempt)) return;
    this.show({
      type: "unsaved",
      attempt: request.attempt,
      docs: request.unsaved,
      lost: request.lost,
      files: [...this.session.texts.unsaved(), ...this.ws.untakenPaths(), ...request.texts],
      subject: this.ws.projectName(),
    });
  }

  /** Saves this window's text files for a close another window agreed to; `false` while typed input is left that the
   *  core did not take (refused, or a draft), which no save writes: it says so, and the window stays open. */
  private async saveWithoutAsking(): Promise<boolean> {
    const result = await this.session.settle({ retry: true });
    const saved = await this.session.texts.saveAll().catch(() => false);
    return !this.warnUntaken(result.drafts) && result.complete && saved;
  }

  /** Whether `inputs` hold typed input the core did not take (refused, or drafts), which no save writes; says so. */
  private warnUntaken(inputs: SourceInput[]): boolean {
    const untaken = [...new Set(inputs.map((input) => input.doc))];
    if (untaken.length > 0 && this.session.alive) {
      const names = untaken.map((doc) => this.ws.fileName(doc)).join(", ");
      this.ws.notify({ kind: "warning", text: msg("save-input-not-saved", { files: names }) });
    }
    return untaken.length > 0;
  }

  /** Before the app decides what closing would lose: what was typed just before goes to the core first, then the
   *  window tells the app which files it holds unsaved now, typed input the core did not take among them. */
  async settleRequested(attempt: number) {
    // What the window shows is asked for only now and then: what changed since goes now, unless that takes long. First,
    // as the user can type on meanwhile.
    const kept = this.ws.keepState?.();
    if (kept) await Promise.race([kept, new Promise((resolve) => setTimeout(resolve, KEEP_MS))]);
    await this.session.settle();
    // The list the page last sent goes first, so that the answer is the newest one the app has.
    await this.ws.textsChanged().catch(() => {});
    await this.answerSettled(attempt);
  }

  /** Tells the app which files the window holds unsaved and holds the page still from then on. Not `async`: nothing can be
   *  waited for between the two, so what is typed is in the list or cannot be typed. */
  private answerSettled(attempt: number): Promise<unknown> {
    // Without an answer the attempt times out and nothing closes.
    if ([...this.session.inputs].some((input) => input.hasPending())) return Promise.resolve();
    const marks = new Map<string, object[]>();
    if (this.session.alive) {
      for (const path of this.session.texts.unsaved()) {
        const buffer = this.session.texts.get(path);
        if (buffer) marks.set(path, [buffer.inputMark]);
      }
      for (const [path, edits] of this.ws.untakenMarks()) {
        marks.set(path, [...(marks.get(path) ?? []), ...edits]);
      }
    }
    const edits = [...marks.values()].map((group) => group.map(versionOf));
    return holdPage(() => commands.answerSettle(attempt, [...marks.keys()], edits)).catch(() => {});
  }

  /** The window lost the focus: what was typed just before goes to the core first, then the core saves if auto-save
   *  says so; input the core refused stays as it is. A slow answer delays the saving, which then still comes. */
  async focusLost() {
    await this.session.settle();
    // Saving by itself reports its own failures as an event.
    if (this.session.alive) void commands.focusLost();
  }

  /** Nothing is left to decide about `docs` in the versions `seen`: taken from disk, reloaded, merged, kept, or back as
   *  last read. A version asked about since is a newer change and stays to be decided. */
  settled(docs: number[], seen = this.asked()) {
    this.withoutDocs(docs, (change) => seen.some((known) => sameChange(known, change)));
    const asked = new Set(this.asked().map((c) => c.doc));
    this.session.externallyChanged = this.session.externallyChanged.filter((doc) => asked.has(doc) || !docs.includes(doc));
  }
}

/** Tells the app the answer to its question `attempt` about closing; a window that cannot answer stays open. */
function answerClose(attempt: number, answer: CloseAnswer) {
  void Promise.resolve(commands.answerClose(attempt, answer)).catch(() => {});
}

function sameChange(a: DiskChange, b: DiskChange): boolean {
  return a.doc === b.doc && a.disk.hash === b.disk.hash;
}

function deleted(change: DiskChange): boolean {
  return change.disk.hash === null;
}

function union(a: number[], b: number[]): number[] {
  return [...new Set([...a, ...b])];
}
