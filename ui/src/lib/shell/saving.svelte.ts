// Save confirmations and failure dialogs.
// The core owns document saves; Save All also saves this window's local text buffers.

import { type CloseAnswer, type CloseRequestedEvent, commands, type ExternallyChanged, type SaveErrorDto, type SaveReport } from "../api/bindings";
import { call } from "../api/core";
import { holdPage } from "./modal";
import type { ProjectSession, SourceInput } from "./session.svelte";
import type { Workspace } from "./workspace.svelte";

/** A question or notice about saving; one shows at a time, the rest wait. */
type SaveDialog =
  /** Files of documents with unsaved changes changed on disk; `saving` if a save found it. */
  | { type: "external"; docs: number[]; deleted: number[]; saving: boolean }
  /** Saving rewrites files in a new layout: asked once per document, the core remembers the answer. */
  | { type: "rewrite"; docs: number[] }
  /** Documents that could not be saved, with the reasons. */
  | { type: "failed"; errors: SaveErrorDto[] }
  /** A merge kept the user's version where the file changed the same parts. */
  | { type: "merged"; conflicts: { doc: number; conflicts: number }[] }
  /** Unsaved changes before closing, of documents and text files (also of other windows of the project), asked for
   *  the app's attempt to close `attempt`; dismissed, the answer is „Cancel“. */
  | { type: "unsaved"; attempt: number; docs: number[]; files: string[]; subject: string }
  /** The text file changed on disk since it was read, and the tab has changes of its own: „Overwrite“ or „Reload“. */
  | { type: "textConflict"; path: string }
  /** The last tab of a text file with unsaved changes closes: save first, or not; Cancel keeps it open. */
  | { type: "closeText"; path: string; proceed: (save: boolean) => Promise<void> }
  /** Leaving one or more source editors would discard local input. */
  | { type: "closeUntaken"; docs: number[]; action: SourceLeaveAction; proceed: () => void; cancel: () => void };

export type SourceLeaveAction = "Close" | "Switch" | "Move" | "Split";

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

  /** Shows `dialog`, or queues it behind the one showing. Files changed on disk join a question about them. */
  show(dialog: SaveDialog) {
    const open = this.dialog;
    if (open?.type === "external" && dialog.type === "external") {
      this.dialog = {
        ...open,
        docs: union(open.docs, dialog.docs),
        deleted: union(open.deleted, dialog.deleted),
        saving: open.saving || dialog.saving,
      };
    } else if (open === null) {
      this.dialog = dialog;
    } else {
      this.waiting.push(dialog);
    }
  }

  /** Closes the dialog showing; the next one waiting comes. A question about closing answers „Cancel“. */
  dismiss() {
    const dialog = this.dialog;
    this.next();
    if (dialog?.type === "unsaved") answerClose(dialog.attempt, "Cancel");
    if (dialog?.type === "closeUntaken") dialog.cancel();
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
    for (const dialog of dialogs) {
      if (dialog?.type === "unsaved") answerClose(dialog.attempt, "Cancel");
      if (dialog?.type === "closeUntaken") dialog.cancel();
    }
  }

  /** Saves every document and text file with unsaved changes (Ctrl+S); `true` if nothing is left unsaved. */
  async saveAll(): Promise<boolean> {
    const [docs, texts] = await Promise.all([
      this.run(() => call(commands.saveAll({ allowRewrite: false })), null),
      this.session.texts.saveAll(),
    ]);
    if (!docs || !texts) return false;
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
      const docs = external.map((e) => e.doc);
      this.session.externallyChanged = union(this.session.externallyChanged, docs);
      const deleted = external.filter((e) => e.code === "ExternallyDeleted").map((e) => e.doc);
      this.show({ type: "external", docs, deleted, saving });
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
      text: `Auto-Save Failed: ${files}`,
      action: () => this.show({ type: "failed", errors: other }),
    });
  }

  /** The core reports files changed on disk while their documents have unsaved changes. */
  externally(event: ExternallyChanged) {
    this.show({ type: "external", docs: event.docs, deleted: event.deleted, saving: false });
  }

  /** „Take External Changes and Discard Mine“. */
  async takeExternal(docs: number[]) {
    this.dismiss();
    try {
      await call(commands.reloadDocuments(docs, true));
      this.settled(docs);
    } catch (err) {
      this.report(err);
    }
  }

  /** „Keep Mine“: the next save overwrites the files; right away if a save asked. */
  async keepMine(docs: number[], save: boolean) {
    this.dismiss();
    try {
      await call(commands.keepMine(docs));
      this.settled(docs);
      if (save) await this.save(docs);
    } catch (err) {
      this.report(err);
    }
  }

  /** „Merge“: three-way on components; where both changed the same, the user's version stays. */
  async merge(docs: number[]) {
    this.dismiss();
    try {
      const report = await call(commands.mergeExternal(docs));
      this.settled(docs);
      const conflicts = report.merged.filter((m) => m.conflicts > 0);
      if (conflicts.length > 0) this.show({ type: "merged", conflicts });
    } catch (err) {
      this.report(err);
    }
  }

  /** „Reformat and Save“. */
  async confirmRewrite(docs: number[]) {
    this.dismiss();
    await this.save(docs, true);
  }

  /** „Overwrite“: the text goes to the file whatever changed there. */
  async overwrite(path: string) {
    this.dismiss();
    await this.session.texts.save(path, true);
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

  /** Answers the question before the last tab of a text file closes. */
  async answerCloseText(save: boolean) {
    const dialog = this.dialog;
    if (dialog?.type !== "closeText") return;
    this.dismiss();
    await dialog.proceed(save);
  }

  /** Answers the question about unsaved changes: save all first, or not. A failed save keeps the window open. */
  async answerUnsaved(save: boolean) {
    const dialog = this.dialog;
    if (dialog?.type !== "unsaved") return;
    this.next();
    const saved = save && (await this.saveAll());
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
      this.ws.notify({ kind: "warning", text: `Input Not Taken Is Not Saved: ${names}` });
    }
    return untaken.length > 0;
  }

  /** Before the app decides what closing would lose: what was typed just before goes to the core first, then the
   *  window tells the app which files it holds unsaved now, typed input the core did not take among them. */
  async settleRequested(attempt: number) {
    await this.session.settle();
    // The list the page last sent goes first, so that the answer is the newest one the app has.
    await this.ws.textsChanged().catch(() => {});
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
    // Without an answer the attempt times out and nothing closes.
    const edits = [...marks.values()].map((group) => group.map(versionOf));
    if ([...this.session.inputs].some((input) => input.hasPending())) return;
    await holdPage(() => commands.answerSettle(attempt, [...marks.keys()], edits)).catch(() => {});
  }

  /** The window lost the focus: what was typed just before goes to the core first, then the core saves if auto-save
   *  says so; input the core refused stays as it is. A slow answer delays the saving, which then still comes. */
  async focusLost() {
    await this.session.settle();
    // Saving by itself reports its own failures as an event.
    if (this.session.alive) void commands.focusLost();
  }

  private settled(docs: number[]) {
    const done = new Set(docs);
    this.session.externallyChanged = this.session.externallyChanged.filter((doc) => !done.has(doc));
  }
}

/** Tells the app the answer to its question `attempt` about closing; a window that cannot answer stays open. */
function answerClose(attempt: number, answer: CloseAnswer) {
  void Promise.resolve(commands.answerClose(attempt, answer)).catch(() => {});
}

function union(a: number[], b: number[]): number[] {
  return [...new Set([...a, ...b])];
}
