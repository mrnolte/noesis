// What a window has of the project it shows: one object from opening to closing. Closing or replacing the project
// ends it and the window starts a new one, so nothing of the old project stays behind by being forgotten in a reset.
// Work that was under way when it ended still finishes into the ended session, which nobody shows; what would reach
// out of it (questions, messages, commands to the core) asks `alive` first.

import type { TreeSnapshot } from "../tools/tree.svelte";
import { SvelteMap } from "svelte/reactivity";
import type { AxiomIdDto, Diagnostic, DocRef, ProjectInfo, UndoStateDto } from "../api/bindings";
import { endNames, EntityNames, showNames } from "../names.svelte";
import { OnItsWay } from "../async/goingon.svelte";
import { Requests } from "../async/requests";
import { clearAnswers } from "../popup/answers";
import { forgetLinks } from "../popup/links";
import { DialogRequests } from "./dialogs.svelte";
import type { Pending, Reveal } from "../problems/navigate";
import { TextBuffers } from "../text/textbuffers.svelte";
import { MissingDeclarations } from "./declarations.svelte";
import { AxiomKeys } from "./persist.svelte";
import { ScopeFilters } from "./scopes.svelte";
import { ValueTypesCache } from "../view/context";
import { FieldEdits } from "../view/fieldedits.svelte";
import { EditorGroups } from "./groups.svelte";
import { Saving } from "./saving.svelte";
import type { ClosedTab, Selection, Tab, ViewHandle, Workspace } from "./workspace.svelte";
import type { InputQueue } from "../source/input";

/** What the session needs of typed input: the queue of a source editor, what is held while the editor is built anew, or
 *  a field of a view being edited. */
export type SourceInput = Pick<InputQueue, "doc" | "base" | "settle" | "end" | "holdsUntaken" | "hasPending" | "inputMark" | "drained">;

export class ProjectSession {
  /** Whether the window still shows this session; an ended one takes no part any more. */
  alive = true;
  readonly dialogs = new DialogRequests();
  /** The names its entities show. */
  readonly names = new EntityNames();
  /** Resolves when the session ends: what waits for an answer about the project stops waiting. */
  readonly ended: Promise<void>;
  private finish: () => void = () => {};
  project: ProjectInfo | null = $state(null);
  tabs: Tab[] = $state([]);
  /** The editor groups and their tabs in order; `tabs` holds the tabs themselves. */
  readonly editors = new EditorGroups();
  current: number | null = $state(null);
  /** The revision `current` was set at: an answer of an older one does not replace it. */
  currentAt = 0;
  /** The ontology chosen for the Language tool window; `null`: the one of the foreground tab. */
  languageDoc: number | null = $state(null);
  /** Documents by id, from views (names for tags and tabs). */
  documents: Map<number, DocRef> = $state(new Map());
  /** The names the core gave the documents, before two with the same name are told apart. */
  readonly rawNames = new Map<number, string>();
  undoState: UndoStateDto | null = $state(null);
  /** The undo states asked for: a step on files moves without a new revision, so only the latest answer counts. */
  readonly undoLoads = new Requests();
  /** The value types of the documents, for the fields of the views. */
  readonly valueTypes = new ValueTypesCache();
  /** The edits of the fields of the views. */
  readonly fieldEdits = new FieldEdits(() => this.alive);
  /** The documents whose undo steps the last change on disk took; the status bar shows it. */
  undoForgotten: number[] = $state([]);
  /** Documents with unsaved changes whose files changed on disk; the core kept them, `saving` asks. */
  externallyChanged: number[] = $state([]);
  /** The tabs closed in this window, the last one last. */
  closed: ClosedTab[] = $state([]);
  /** What was selected last in Entities or Project. */
  selection: Selection | null = $state(null);
  /** Only the latest navigation may choose a destination. */
  readonly places = new Requests();
  readonly sourceNavigation = new Requests();
  /** What the focus mode shows: a tab outside the groups, whose target follows each choice; `null` with nothing. */
  focusTab: Tab | null = $state(null);
  /** What the focus mode showed before, the latest last, and what it showed after going back (Go Back / Go Forward). */
  focusBack: Selection[] = $state([]);
  focusForward: Selection[] = $state([]);
  /** The rows of axioms each view tab would move (its selection, else its focused row), by tab id: for
   *  „Refactor ▸ Move Axioms to Ontology…“. */
  readonly movable = new SvelteMap<string, () => AxiomIdDto[]>();
  /** The diagnostics of the last rejected command: their places are marked until the model changes or Esc. */
  rejected: Diagnostic[] = $state([]);
  /** A place of a problem to show in its tab once the tab has its view or text: scroll to it, pin the popup. Going
   *  anywhere else drops it, and so does a click or key meanwhile: it must not take the focus from there. */
  readonly pendingReveal = new OnItsWay<Pending<Reveal>>();
  /** A line (from 1) to show in the text tab of `path` once its text is there; dropped as `pendingReveal`. */
  readonly pendingLine = new OnItsWay<Pending<{ path: string; line: number }>>();
  /** A heading to show in the text tab of `path` once its Markdown is rendered; dropped as `pendingReveal`. */
  readonly pendingAnchor = new OnItsWay<Pending<{ path: string; anchor: string }>>();
  readonly filters = new ScopeFilters();
  /** The problems counted by the pill the user clicked, which the Problems window lists alone until the user removes
   *  this filter; `title` names what the editor shows. */
  pillFilter: { ids: string[]; title: string } | null = $state.raw(null);
  /** The stable keys of the axioms of the kept UI state. */
  readonly axiomKeys = new AxiomKeys();
  /** The widths of table columns the user dragged, by table kind and column. */
  columns: Record<string, number> = $state({});
  /** The trees of the tool windows, kept while one is rebuilt (another mode) and for the saved state. */
  trees: Record<string, TreeSnapshot> = {};
  /** How far each tab bar is scrolled, by group id (not reactive). */
  tabScroll: Record<string, number> = {};
  /** The editor tabs, by tab id (not reactive). */
  readonly views = new Map<string, ViewHandle>();
  /** The input of the source editors and of the fields being edited that is not yet answered, also of ones gone
   *  meanwhile; saving sends it first, and it ends with the session (not reactive). */
  readonly inputs = new Set<SourceInput>();
  /** The source editors, by tab id (not reactive). */
  readonly sources = new Map<string, import("@codemirror/view").EditorView>();
  /** The input of each source editor, by tab id (not reactive). */
  readonly sourceInputs = new Map<string, SourceInput>();
  /** Saving and its questions. */
  readonly saving: Saving;
  /** The question whether to add declarations a change needs. */
  readonly declarations: MissingDeclarations;
  /** The texts of the text tabs. */
  readonly texts: TextBuffers;

  constructor(ws: Workspace) {
    this.ended = new Promise((resolve) => (this.finish = resolve));
    showNames(this.names);
    this.saving = new Saving(ws, this);
    this.declarations = new MissingDeclarations((err) => {
      if (this.alive) ws.report(err);
    });
    this.texts = new TextBuffers({
      notify: (notice) => {
        if (this.alive) ws.notify(notice);
      },
      report: (err) => {
        if (this.alive) ws.report(err);
      },
      askConflict: (path, disk) => this.saving.show({ type: "textConflict", path, disk }),
      changed: () => ws.textsChanged(),
      shows: (path) => !this.alive || ws.showsFile(path),
    });
  }

  /** Wait for the selected editors. Read the result again after an asynchronous save:
   * editors can join the session or acquire drafts while the writer runs. */
  async settle(scope: { docs?: number[] | null; editors?: SourceInput[]; retry?: boolean } = {}) {
    const selected = () => (scope.editors ?? [...this.inputs]).filter((input) =>
      !scope.docs || scope.docs.includes(input.doc));
    await Promise.all(selected().map((input) => input.settle(scope.retry ?? false).catch(() => {})));
    return {
      get drafts() {
        return selected().filter((input) => input.holdsUntaken());
      },
      get complete() {
        return !selected().some((input) => input.holdsUntaken() || input.hasPending());
      },
    };
  }

  /** The project leaves the window: questions, texts and timers of it go. */
  end() {
    this.alive = false;
    this.dialogs.end();
    endNames(this.names);
    this.places.end();
    this.pendingReveal.value = null;
    this.pendingLine.value = null;
    this.pendingAnchor.value = null;
    this.sourceNavigation.end();
    for (const input of this.inputs) input.end();
    this.inputs.clear();
    this.sourceInputs.clear();
    clearAnswers();
    forgetLinks();
    this.finish();
    this.saving.reset();
    this.declarations.reset();
    this.texts.reset();
  }
}
