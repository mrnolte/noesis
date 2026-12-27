// Native file drops use the core's path classification, never filename extensions.
// Project-tool drops copy into the pointed folder; editor drops open tabs or ask how to handle external ontologies.

import { type AddedFile, type AddSource, commands, type CopyPolicy, type ExternalDrop, type Message, type PathInfo, type SkipReason } from "../api/bindings";
import { call } from "../api/core";
import { dragging, type Point } from "../drag/drag.svelte";
import { icons } from "../icons";
import { changeUiSetting, uiSettings } from "../settings.svelte";
import { fileName, parentOf } from "../paths";
import type { ProjectSession } from "./session.svelte";
import type { TabDrop } from "./tabdrop";
import type { TabTarget, Workspace } from "./workspace.svelte";
import { msg, t } from "../i18n/i18n.svelte";

/** How long a copied ontology may take until the watcher loaded it; then it opens as text. */
const LOAD_WAIT_MS = 15000;

/** What a drop on the editor does with one path, in the order dropped. */
type EditorItem =
  /** A tab right away: a file of the project, or another file from outside as text. */
  | { type: "tab"; target: TabTarget }
  /** An ontology or catalog from outside: the question decides. */
  | { type: "external"; path: string; name: string }
  /** A folder: opened as a project. */
  | { type: "folder"; path: string; name: string };

/** What the core's answer says each dropped path does over the editor. */
export function editorItems(paths: PathInfo[]): EditorItem[] {
  return paths.map((info): EditorItem => {
    if (info.kind === "Folder") return { type: "folder", path: info.path, name: info.name };
    if (info.relative !== null) {
      // In the project: a loaded ontology as itself, any other file as text (until there is a catalog editor).
      return info.doc !== null
        ? { type: "tab", target: { type: "ontology", doc: info.doc } }
        : { type: "tab", target: { type: "file", path: info.relative } };
    }
    if (info.kind === "Ontology" || info.kind === "Catalog") return { type: "external", path: info.path, name: info.name };
    return { type: "tab", target: { type: "file", path: info.path } };
  });
}

/** The folder of the Project tool window a drop at `element` copies into: the folder under it, the folder of a
 *  file, the project folder on free space; `null` outside the Project tool window. */
export function folderUnder(element: Element | null): string | null {
  const tool = element?.closest('[data-tool="project"]');
  if (!tool || !element) return null;
  const file = element.closest('[role="treeitem"]')?.querySelector<HTMLElement>("[data-file]");
  if (!file) return "";
  const path = file.dataset.file ?? "";
  return file.dataset.kind === "Folder" ? path : parentOf(path);
}

/** „Copy into Project / Open as Project“ for ontologies and catalogs from outside. */
interface ExternalQuestion {
  names: string[];
  /** Whether „Copy into Project“ is offered: not for a project of one file. */
  addable: boolean;
}

/** „<Name> Already Exists“ while copying. */
interface ConflictQuestion {
  name: string;
  /** More names are taken after this one: „Apply to All“ shows. */
  more: boolean;
}

export class FileDrops {
  /** The question about ontologies and catalogs from outside, while it shows. */
  external: ExternalQuestion | null = $state(null);
  /** The question about a taken name, while it shows. */
  conflict: ConflictQuestion | null = $state(null);
  private answerExternal: ((answer: { choice: ExternalDrop | null; remember: boolean }) => void) | null = null;
  private answerConflict: ((answer: { policy: CopyPolicy | null; all: boolean }) => void) | null = null;
  private ws: Workspace;
  private openAsProject: (path: string, name: string) => void;
  private elementAt: (x: number, y: number) => Element | null;
  /** The names of the files dragged in, for the picture. */
  private names: string[] = [];
  /** The drops not yet done, one after another. */
  private queue: Promise<unknown> = Promise.resolve();
  /** The project of the drop under way. */
  private session: ProjectSession | null = null;
  /** What answers each open question with Cancel. */
  private cancels = new Set<() => void>();

  constructor(
    ws: Workspace,
    openAsProject: (path: string, name: string) => void,
    elementAt: (x: number, y: number) => Element | null = (x, y) => document.elementFromPoint(x, y),
  ) {
    this.ws = ws;
    this.openAsProject = openAsProject;
    this.elementAt = elementAt;
  }

  /** Files came over the window (`paths`, absolute). */
  enter(paths: string[], point: Point) {
    this.names = paths.map(fileName);
    this.over(point);
  }

  /** The pointer moved with the files: the folder of the Project tool window lights up, or the editor shows where
   *  they open. */
  over(point: Point) {
    const folder = folderUnder(this.elementAt(point.x, point.y));
    this.ws.dropFolder = folder;
    if (folder !== null || !this.ws.editorDrop) {
      this.clearPreview();
      return;
    }
    const title = this.names.length > 1 ? t("files-count", { count: this.names.length }) : (this.names[0] ?? "");
    dragging.item = { title, icon: icons.fileText };
    dragging.x = point.x;
    dragging.y = point.y;
    dragging.target = this.ws.editorDrop.find(point);
  }

  /** The files left the window, or the drag was cancelled. */
  leave() {
    this.ws.dropFolder = null;
    this.clearPreview();
  }

  private clearPreview() {
    dragging.item = null;
    dragging.target = null;
  }

  /** The files were dropped at `point`. Drops run one after another, so one question shows at a time; each belongs
   *  to the project it was dropped on and ends with it, its question too. */
  async drop(paths: string[], point: Point) {
    const folder = folderUnder(this.elementAt(point.x, point.y));
    const target = folder === null ? (this.ws.editorDrop?.find(point)?.value ?? null) : null;
    this.leave();
    if (paths.length === 0 || this.ws.project === null) return;
    const session = this.ws.session;
    const run = this.queue.then(() => this.run(session, paths, folder, target));
    this.queue = run.catch(() => {});
    await run;
  }

  private async run(session: ProjectSession, paths: string[], folder: string | null, target: TabDrop | null) {
    if (!session.alive) return;
    this.session = session;
    try {
      if (folder !== null) await this.copyIntoFolder(paths, folder);
      else if (this.ws.editorDrop) await this.openInEditor(paths, target);
    } catch (err) {
      if (session.alive) this.ws.report(err);
    } finally {
      this.session = null;
    }
  }

  /** Whether the project of the drop under way is still the window's. */
  private alive(): boolean {
    return this.session?.alive ?? false;
  }

  /** Over the Project tool window: copies there, folders with their content; the copied ones are selected. */
  private async copyIntoFolder(paths: string[], folder: string) {
    const added = await this.copy(paths, folder);
    if (!this.alive()) return;
    const first = added.find((a) => a.path !== null)?.path;
    if (first) this.ws.reveal?.(first);
  }

  /** Copies `sources` into `folder` of the project, asking about every taken name (or once for all). Each answer
   *  belongs to the source it was asked for, by its place among the sources, and a replacement to the version of the
   *  file the question was about. */
  private async copy(sources: string[], folder: string): Promise<AddedFile[]> {
    const taken = await call(commands.addConflicts(sources, folder));
    if (!this.alive()) return [];
    const copies: AddSource[] = sources.map((path) => ({ path, policy: "KeepBoth", confirmed: null }));
    let all: CopyPolicy | null = null;
    for (const [i, conflict] of taken.entries()) {
      const copy = copies[conflict.source];
      if (!copy) continue;
      copy.confirmed = conflict.version;
      if (all !== null) {
        copy.policy = all;
        continue;
      }
      const answer = await this.askConflict({ name: conflict.name, more: i < taken.length - 1 });
      if (answer.policy === null || !this.alive()) return [];
      copy.policy = answer.policy;
      if (answer.all) all = answer.policy;
    }
    const added = await call(commands.addFiles(copies, folder));
    if (!this.alive()) return [];
    const skipped = added.flatMap((a) => a.skipped);
    if (skipped.length > 0) {
      const why: Record<SkipReason, Message> = {
        FolderLink: msg("drop-link"),
        Unreadable: msg("drop-unreadable"),
        TargetExists: msg("drop-there"),
        TargetChanged: msg("drop-changed"),
        LinkedTarget: msg("drop-behind-link"),
      };
      const files = skipped
        .map((s) => ({ file: fileName(s.path), why: s.reason === "Unreadable" && s.detail ? msg("drop-unreadable-why", { why: s.detail }) : why[s.reason] }))
        .reduce<Message | null>((files, one) => (files ? msg("drop-file-next", { files, ...one }) : msg("drop-file-why", one)), null);
      this.ws.notify({ kind: "warning", text: msg("drop-not-copied", { files: files ?? "" }) });
    }
    return added;
  }

  /** Over the editor: opens what was dropped where it was dropped, in the order dropped. */
  private async openInEditor(paths: string[], value: TabDrop | null) {
    const inspected = await call(commands.inspectPaths(paths));
    if (!this.alive()) return;
    const items = editorItems(inspected.paths);
    // A file from the Explorer ends the focus mode; it opens as a new tab in the focused group.
    const focus = this.ws.focusMode;
    if (focus && !(await this.ws.exitFocus())) return;
    if (!this.alive()) return;
    const place = focus || value === null || (value.type !== "move" && value.type !== "split") ? null : value;
    const externals = items.filter((i): i is Extract<EditorItem, { type: "external" }> => i.type === "external");
    const folder = items.find((i): i is Extract<EditorItem, { type: "folder" }> => i.type === "folder");
    /** The tabs of the ontologies copied from outside, by the path they came from. */
    const copied = new Map<string, TabTarget>();
    let asProject: Extract<EditorItem, { type: "external" }> | null = null;
    // The files from outside do not keep the dropped files of the project from opening: not on Cancel, not if copying
    // fails.
    try {
      if (externals.length > 0) {
        const choice = await this.externalChoice(externals.map((e) => e.name), inspected.addable);
        if (choice === "OpenAsProject") {
          asProject = externals[0];
        } else if (choice === "CopyIntoProject") {
          const added = (await this.copy(
            externals.map((e) => e.path),
            "",
          )).filter((a) => a.path !== null);
          const tabs = await Promise.all(added.map((a) => this.loaded(a.path ?? "")));
          added.forEach((a, i) => {
            const tab = tabs[i];
            if (tab) copied.set(a.source, tab);
          });
        }
      }
    } catch (err) {
      if (this.alive()) this.ws.report(err);
    }
    if (!this.alive()) return;
    const targets = items.flatMap((item) => {
      if (item.type === "tab") return [item.target];
      const tab = item.type === "external" ? copied.get(item.path) : undefined;
      return tab ? [tab] : [];
    });
    await this.openTabs(targets, place);
    // Opening the tabs waits for the files: the project may have closed meanwhile, and its drop opens nothing more.
    if (!this.alive()) return;
    if (asProject) this.openAsProject(asProject.path, asProject.name);
    if (folder) this.openAsProject(folder.path, folder.name);
  }

  /** Opens `targets` in their order: the first where the drop placed it, the others after it. Returns where the
   *  next one goes. */
  private async openTabs(targets: TabTarget[], place: TabDrop | null): Promise<TabDrop | null> {
    let next = place;
    for (const target of targets) {
      if (target.type === "file" && !(await this.ws.texts.open(target.path))) continue;
      if (!this.alive()) return next;
      next = await this.ws.openPlaced(target, next);
      if (next === null) break;
    }
    return next;
  }

  /** What to do with ontologies and catalogs from outside: the answer kept with „Don't Ask Again“, else asked. The
   *  kept answer comes with the user's settings, a moment after it was given. */
  private async externalChoice(names: string[], addable: boolean): Promise<ExternalDrop | null> {
    const kept = uiSettings.current?.externalDrop ?? null;
    if (kept === "OpenAsProject" || (kept === "CopyIntoProject" && addable)) return kept;
    const answer = await this.ask<{ choice: ExternalDrop | null; remember: boolean }>(
      (resolve) => {
        this.answerExternal = resolve;
        this.external = { names, addable };
      },
      () => this.answerExternalQuestion(null, false),
    );
    if (answer.choice !== null && answer.remember) void changeUiSetting({ externalDrop: answer.choice }).catch((err) => this.ws.report(err));
    return answer.choice;
  }

  /** The answer to „Copy into Project / Open as Project“; `null` is Cancel. */
  answerExternalQuestion(choice: ExternalDrop | null, remember: boolean) {
    const resolve = this.answerExternal;
    this.external = null;
    this.answerExternal = null;
    resolve?.({ choice, remember });
  }

  private askConflict(question: ConflictQuestion): Promise<{ policy: CopyPolicy | null; all: boolean }> {
    return this.ask<{ policy: CopyPolicy | null; all: boolean }>(
      (resolve) => {
        this.answerConflict = resolve;
        this.conflict = question;
      },
      () => this.answerConflictQuestion(null, false),
    );
  }

  /** Shows a question with `show`; its answer. `cancel` answers it with Cancel once the project of the drop ends or
   *  the window lets go of its drops (`dispose`). */
  private ask<T>(show: (resolve: (answer: T) => void) => void, cancel: () => void): Promise<T> {
    const session = this.session;
    return new Promise<T>((resolve) => {
      let open = true;
      const end = () => {
        if (open) cancel();
      };
      show((value: T) => {
        if (!open) return;
        open = false;
        this.cancels.delete(end);
        resolve(value);
      });
      this.cancels.add(end);
      void session?.ended.then(end);
    });
  }

  /** The window lets go of its drops: an open question is answered with Cancel, so later drops do not wait. */
  dispose() {
    for (const cancel of [...this.cancels]) cancel();
  }

  /** The answer to „<Name> Already Exists“; `null` cancels the copying. */
  answerConflictQuestion(policy: CopyPolicy | null, all: boolean) {
    const resolve = this.answerConflict;
    this.conflict = null;
    this.answerConflict = null;
    resolve?.({ policy, all });
  }

  /** The tab of a file copied into the project (relative `path`): its ontology once the watcher loaded it, else
   *  (a catalog, an ontology that does not load) the file as text. */
  private async loaded(path: string): Promise<TabTarget | null> {
    const end = Date.now() + LOAD_WAIT_MS;
    for (;;) {
      // The path is relative to the project of the drop; after it ended, it would name a file of the next one.
      if (!this.alive()) return null;
      const [info] = (await call(commands.inspectPaths([path]))).paths;
      if (info?.doc !== null && info?.doc !== undefined) return { type: "ontology", doc: info.doc };
      if (info?.kind !== "Ontology" || Date.now() > end) return { type: "file", path };
      await new Promise((resolve) => setTimeout(resolve, 200));
    }
  }
}
