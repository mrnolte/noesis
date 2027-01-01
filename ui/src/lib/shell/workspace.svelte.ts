// The state of the window: the open project, the tabs with their mode and folding, and the
// documents for tags. Views live in their tabs; this only routes events and opens tabs. No ontology logic.

import { copyText } from "../clipboard";
import { Listeners } from "./listeners";
import type { TreeSnapshot } from "../tools/tree.svelte";
import {
  commands,
  events,
  type DocRef,
  type DocumentInfo,
  type EntriesFollowed,
  type ExternallyChanged,
  type Diagnostic,
  type CoreEventKind,
  type DiagnosticsChanged,
  type ModelChanged,
  type ProjectInfo,
  type ScreenPoint,
  type PriorityDto,
  type TaskStatusDto,
  type ToolGoal,
  type UndoStateDto,
} from "../api/bindings";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { SvelteMap, SvelteSet } from "svelte/reactivity";
import { logError, sendLog } from "./errors";
import { call, type Caught, CoreError, Refused, messageOf, newer } from "../api/core";
import { EventStream } from "../api/stream";
import { WebFetches } from "./webfetches.svelte";
import { copyFolding, folding, withIdentity, type Folding } from "../view/flatten";
import type { AxiomIdDto, EntityKindDto, Message, RowOrder, TabTransfer, WideTables } from "../api/bindings";
import type { EditorGroups, Side } from "./groups.svelte";
import { Notifications, type Notification, type NotificationAction } from "./notifications.svelte";
import type { DialogRequest } from "./dialogs.svelte";
import { answersReordered } from "../popup/answers";
import { openLocation } from "../problems/navigate";
import { heldName, irisInMessage } from "../names.svelte";
import { type Given, msg, noticeId, sameMessage, t, withIris, worded } from "../i18n/i18n.svelte";
import { runFix } from "../problems/quickfix";
import type { Pending, Reveal } from "../problems/navigate";
import type { ToolId } from "../tools/layout.svelte";
import type { Saving, SourceLeaveAction } from "./saving.svelte";
import type { MissingDeclarations } from "./declarations.svelte";
import { uiSettings } from "../settings.svelte";
import { fileName, isAbsolute, isMarkdown, shownText, stemOf, toldApart } from "../paths";
import type { TextBuffers } from "../text/textbuffers.svelte";
import { ProjectSession, type SourceInput } from "./session.svelte";

/** Where „New Entity“ was asked for: a kind to choose, a fixed kind, or a fixed kind
 *  below a parent. */
export type NewEntityContext =
  | { type: "any"; kind: EntityKindDto }
  | { type: "kind"; kind: EntityKindDto }
  | { type: "below"; kind: EntityKindDto; parent: string; name: string };
import { holdPage } from "./modal";
import type { ToolOpen } from "../api/bindings";
import { toolTargetOf, transferOf } from "./transfer";
import type { MenuEntry } from "./menu";
import { applyTabDrop, type TabDrop } from "./tabdrop";
import { pointer, scopeMenu, type ScopeSetting } from "./scope";

/** The id of the label of the change the core makes when files changed on disk. */
export const EXTERNAL_CHANGE = "undo-external-change";

/** How opening a project in this window ended. */
export type OpenOutcome =
  | { type: "opened" }
  /** Another window shows the project and came to the front. */
  | { type: "elsewhere" }
  /** The core refused to replace the project of this window; it stays. */
  | { type: "kept" }
  /** The user kept the project of this window: „Cancel“ in the question about unsaved changes. */
  | { type: "stayed" }
  | { type: "cancelled" }
  | { type: "failed"; message: Message };

/** A message in the status bar; `action` runs on a click. */
interface Notice {
  /** The core or the native window already told the log. */
  reported?: boolean;
  kind: "info" | "warning";
  text: Message;
  /** Its quick fix („Show Details“ unless `label` says otherwise). */
  action?: () => void;
  label?: Message;
}

/** What a tab shows: an ontology, an entity, or a file as text, its path relative
 *  to the project folder with `/` or absolute outside it. */
export type TabTarget = { type: "ontology"; doc: number } | { type: "entity"; iri: string } | { type: "file"; path: string };

/** The kind of a tab, for its badge. */
export type TabKind = EntityKindDto | "Ontology" | "File";

/** How a tab shows a Markdown file. */
export type FileView = "source" | "both" | "rendered";

/** What a tab shows of its target, in one word for the saved state, a closed tab and another window: `editor` or
 *  `source`; of a file `editor` (its text), `both` or `rendered`. */
export function shownMode(tab: Tab): string {
  if (tab.target.type !== "file") return tab.mode;
  return tab.fileView === "source" ? "editor" : tab.fileView;
}

/** The fields of a tab of `target` that shows `mode`; a word the target does not know gives its usual view. */
export function modeFields(target: TabTarget, mode: string | null | undefined): Pick<Tab, "mode" | "fileView"> {
  if (target.type === "file") return { mode: "editor", fileView: mode === "both" || mode === "rendered" ? mode : "source" };
  return { mode: mode === "source" ? "source" : "editor", fileView: "source" };
}

/** Whether `target` shows a Markdown file, which has several views. */
export function showsMarkdown(target: TabTarget): boolean {
  return target.type === "file" && isMarkdown(target.path);
}

/** Whether a tab of `target` has more than one view: a file that is no Markdown shows its text only. */
export function hasViews(target: TabTarget): boolean {
  return target.type !== "file" || showsMarkdown(target);
}

export interface Tab {
  /** Its own id: the same target can show in several groups. */
  id: string;
  /** What it shows, as a key (`targetKey`). */
  key: string;
  target: TabTarget;
  /** The preview tab: it shows what was selected last in a tool window. */
  preview: boolean;
  /** Editor or source text, kept per tab. */
  mode: "editor" | "source";
  /** The mode before a jump to a problem changed it: what the tab shows next has it again. */
  modeBefore?: "editor" | "source";
  /** The view of a Markdown file; any other file shows its text whatever this says. */
  fileView: FileView;
  title: string;
  kind: TabKind;
  readOnly: boolean;
  dirty: boolean;
  /** Its text file was deleted. */
  gone?: boolean;
  /** Its source editor holds text the core did not take: the editor stays (hidden in the editor mode) so that the
   *  text is not lost by switching modes. */
  untaken?: boolean;
  /** Local input is pending, in flight or refused. */
  sourceBusy?: boolean;
  /** Rebuild a surviving source pane after its local queue is discarded. */
  sourceMount?: object;
  folding: Folding;
  scrollTop: number;
  /** The key of the focused item, kept across patches. */
  focus: string | null;
}

/** The id of the preview tab. */
export const PREVIEW = "preview";

/** The id of the tab the focus mode shows. */
export const FOCUS = "focus";

/** A closed tab, to open again where it was. An ontology tab keeps its document's id, not
 *  its name, so that renaming or moving the file does not matter. */
export interface ClosedTab {
  target: TabTarget;
  title: string;
  kind: TabKind;
  mode: string;
  group: string;
  index: number;
  pinned: boolean;
}

/** How many closed tabs a window keeps. */
const CLOSED_MAX = 30;

/** Where a tab leads to what it shows in the lists of the project window. */
export interface Lists {
  /** Shows the Project tool window with the file of `doc` selected. */
  selectInProject(doc: number): void;
  /** Shows the Project tool window with the file `path` (absolute) selected. */
  selectFileInProject(path: string): void;
  /** Shows the Entities tool window with the entity `iri` selected; without `front` a window of its own that shows
   *  already stays where it is. */
  selectInEntities(iri: string, front?: boolean): void;
}

/** What the window around the editors offers the tab bar, where it has tool windows (the project window). */
interface EditorShell extends Lists {
  /** Whether „Maximize Editor“ hid all tool windows. */
  maximized(): boolean;
  /** Maximize Editor / Restore Layout (Ctrl+Shift+F12, double click on a tab). */
  toggleMaximized(): void;
}

/** How a window keeps its UI state: read before a project opens (`path`) and again once it is open (`null`: the state
 *  the app holds for it and will write), then built again; `false` if there was nothing to build. */
export interface SavedState {
  before(path: string | null): Promise<void>;
  after(): Promise<boolean>;
}

/** What a tab shows, as a key: tabs with the same key show the same. */
function targetKey(target: TabTarget): string {
  if (target.type === "ontology") return `doc:${target.doc}`;
  return target.type === "file" ? `file:${target.path}` : `iri:${target.iri}`;
}

/** What the Language tool window explains. */
interface LanguageUi {
  doc: number | null;
  side: "Ontology" | "Closure";
  tab: string;
  focus: string | null;
  foreground: boolean;
}

/** The languages of the system, for the labels of names when the project sets none. */
function systemLanguages(): string[] {
  return typeof navigator === "undefined" ? [] : [...(navigator.languages ?? [])];
}

/** What was selected last in a tool window, for the preview tab. */
export interface Selection {
  target: TabTarget;
  title?: string;
  kind?: TabKind;
}

type Listener = (event: ModelChanged) => void;

/** How many steps back the focus mode remembers. */
const FOCUS_HISTORY = 50;

/**
 * What a measurement learns about a patch: when the event came, when its data was in JS, when it was arranged,
 * when painted; how long flattening and the height index took in between (ms).
 */
export interface PatchTiming {
  tab: string;
  received: number;
  data: number;
  /** The view is patched (`patchEntity`, `patchOntology`). */
  arranged: number;
  /** Time in `flatten` (ms). */
  flatten: number;
  /** Time for the height index of the list (ms). */
  index: number;
  /** The DOM shows the patch (Svelte updated it); layout and paint follow. */
  updated: number;
  painted: number;
  axioms: number;
}

/** What an editor tab offers a measurement. */
export interface ViewHandle {
  list():
    | {
        scrollTo(y: number): void;
        scrollToIndex(i: number, align?: "start" | "nearest"): void;
        totalHeight(): number;
        element(): HTMLDivElement | undefined;
      }
    | undefined;
  items(): { key: string }[];
  view(): import("../view/model").Arranged | null;
  foldAll(open: boolean): void;
}

/** The order of task priorities, as in the core. */
const RANK: Record<PriorityDto, number> = { Low: 0, Medium: 1, High: 2 };

/** What the Problems tool window can group by. */
export const PROBLEM_GROUPINGS = ["file", "severity", "entity"] as const;
export type ProblemGrouping = (typeof PROBLEM_GROUPINGS)[number];

export class Workspace {
  /** Everything of the project the window shows; a new one when the project closes or another one opens. */
  session: ProjectSession = $state(new ProjectSession(this));

  /** The open project; its folder is also the one paths in popups are shown relative to. */
  get project(): ProjectInfo | null {
    return this.session.project;
  }
  set project(info: ProjectInfo | null) {
    this.session.project = info;
  }
  get tabs(): Tab[] {
    return this.session.tabs;
  }
  set tabs(tabs: Tab[]) {
    this.session.tabs = tabs;
  }
  /** The editor groups and their tabs in order; `tabs` holds the tabs themselves. */
  get editors(): EditorGroups {
    return this.session.editors;
  }
  /** The latest revision the UI knows; it stays across projects, so that answers older than a close are dropped. */
  revision = $state(0);
  get current(): number | null {
    return this.session.current;
  }
  set current(doc: number | null) {
    this.session.current = doc;
  }
  /** Documents by id, from views (names for tags and tabs). */
  get documents(): Map<number, DocRef> {
    return this.session.documents;
  }
  set documents(documents: Map<number, DocRef>) {
    this.session.documents = documents;
  }
  #tasks: TaskStatusDto[] = $state([]);
  /** Queued, running and paused tasks, most important first, as the core lists them: the status bar shows the first. */
  get tasks(): TaskStatusDto[] {
    return this.#tasks;
  }
  set tasks(tasks: TaskStatusDto[]) {
    this.#tasks = [...tasks].sort((a, b) => RANK[b.priority] - RANK[a.priority] || a.id - b.id);
  }
  /** The web imports being fetched anew. */
  readonly webFetches = new WebFetches(() => this.#tasks);
  get undoState(): UndoStateDto | null {
    return this.session.undoState;
  }
  set undoState(state: UndoStateDto | null) {
    this.session.undoState = state;
  }
  /** Every message of the window, as popups and for the Notifications tool window. */
  readonly notifications = new Notifications();
  opening = $state(false);
  /** The project being opened, while it opens: the window shows its name. */
  openingPath: string | null = $state(null);
  /** The project of this window is being replaced („This Window“): the old one goes from the window as soon as
   *  the core closed it. */
  private replacing = false;
  get dialog() {
    return this.session.dialogs;
  }
  /** The documents whose undo steps the last change on disk took; the status bar shows it. */
  get undoForgotten(): number[] {
    return this.session.undoForgotten;
  }
  set undoForgotten(docs: number[]) {
    this.session.undoForgotten = docs;
  }
  /** The tabs closed in this window, the last one last. */
  get closed(): ClosedTab[] {
    return this.session.closed;
  }
  set closed(closed: ClosedTab[]) {
    this.session.closed = closed;
  }
  /** The rows of axioms each view tab would move, by tab id. */
  get movable(): SvelteMap<string, () => AxiomIdDto[]> {
    return this.session.movable;
  }
  /** The diagnostics of the last rejected command: their places are marked until the model changes or Esc. */
  get rejected(): Diagnostic[] {
    return this.session.rejected;
  }
  set rejected(rejected: Diagnostic[]) {
    this.session.rejected = rejected;
  }
  /** A place of a problem to show in its tab, see the session. */
  get pendingReveal(): Pending<Reveal> | null {
    return this.session.pendingReveal.value;
  }
  set pendingReveal(reveal: Pending<Reveal> | null) {
    this.session.pendingReveal.value = reveal;
  }
  /** A line to show in a text tab, see the session. */
  get pendingLine(): Pending<{ path: string; line: number }> | null {
    return this.session.pendingLine.value;
  }
  set pendingLine(line: Pending<{ path: string; line: number }> | null) {
    this.session.pendingLine.value = line;
  }
  /** A heading to show in a text tab, see the session. */
  get pendingAnchor(): Pending<{ path: string; anchor: string }> | null {
    return this.session.pendingAnchor.value;
  }
  set pendingAnchor(anchor: Pending<{ path: string; anchor: string }> | null) {
    this.session.pendingAnchor.value = anchor;
  }
  /** A new destination cancels lookups and places waiting for their editor. */
  dropPlaces() {
    this.session.places.drop();
    this.pendingReveal = null;
    this.pendingLine = null;
    this.pendingAnchor = null;
  }
  /** The kind of the entity the user chose last by hand, in a tree or by its tab: what „+“ of the Entities tool
   *  window makes. */
  lastKind: EntityKindDto = $state("Class");
  /** What was selected last in Entities or Project. */
  get selection(): Selection | null {
    return this.session.selection;
  }
  set selection(selection: Selection | null) {
    this.session.selection = selection;
  }
  /** The focus mode of this window: no tab bars, one surface with what was chosen last. The groups and
   *  their tabs stay as they are meanwhile. */
  focusMode = $state(false);
  /** What the focus mode shows: a tab outside the groups, whose target follows each choice; `null` with nothing. */
  get focusTab(): Tab | null {
    return this.session.focusTab;
  }
  set focusTab(tab: Tab | null) {
    this.session.focusTab = tab;
  }
  /** What the focus mode showed before, the latest last, and what it showed after going back (Go Back / Go Forward). */
  get focusBack(): Selection[] {
    return this.session.focusBack;
  }
  set focusBack(back: Selection[]) {
    this.session.focusBack = back;
  }
  get focusForward(): Selection[] {
    return this.session.focusForward;
  }
  set focusForward(forward: Selection[]) {
    this.session.focusForward = forward;
  }
  /** The tabs whose button is scrolled out of sight in their bar: their view shows badge and title above its content.
   */
  readonly offBar = new SvelteSet<string>();
  /** Whether the IRI line of a view stays at the top while it is scrolled out of sight. */
  pinIri = $state(true);
  /** The order in which the views show rows: the setting `editor.row_order`. */
  get rowOrder(): RowOrder {
    return uiSettings.current?.rowOrder ?? "Custom";
  }

  /** How tables wider than the view show: the setting `editor.wide_tables`. */
  get wideTables(): WideTables {
    return uiSettings.current?.wideTables ?? "Scroll";
  }
  /** Whether empty sections take less room: the setting `editor.compact_empty_sections`. */
  get compactEmptySections(): boolean {
    return uiSettings.current?.compactEmptySections ?? true;
  }
  /** What the Problems tool window groups by. */
  problemGrouping = $state<ProblemGrouping>("file");
  /** The Problems tool window: the groups the user closed, one by one and all of a grouping at once, with those opened
   *  again; the severities shown, empty: all, and whether problems name their rules. */
  problemsUi = $state<{ collapsed: string[]; allCollapsed: { [grouping in ProblemGrouping]?: string[] }; severities: import("../api/bindings").Severity[]; foreground: boolean; rules: boolean }>({
    collapsed: [],
    allCollapsed: {},
    severities: [],
    foreground: false,
    rules: false,
  });
  /** Whether the taxonomies mark where an entity is declared, bold here, italic outside the closure: the setting
   *  `editor.mark_declared`. */
  get markDeclared(): boolean {
    return uiSettings.current?.markDeclared ?? true;
  }
  /** The filter of every taxonomy and of every editor's axioms (View ▸ Filter); chosen ones name documents. */
  get taxonomyScope(): ScopeSetting {
    return this.session.filters.taxonomyScope;
  }
  set taxonomyScope(scope: ScopeSetting) {
    this.session.filters.taxonomyScope = scope;
  }
  get axiomScope(): ScopeSetting {
    return this.session.filters.axiomScope;
  }
  set axiomScope(scope: ScopeSetting) {
    this.session.filters.axiomScope = scope;
  }
  /** The filters single tool windows (by id) and editor tabs (by tab id) set for themselves. */
  get toolScopes(): Record<string, ScopeSetting> {
    return this.session.filters.toolScopes;
  }
  set toolScopes(scopes: Record<string, ScopeSetting>) {
    this.session.filters.toolScopes = scopes;
  }
  get tabScopes(): Record<string, ScopeSetting> {
    return this.session.filters.tabScopes;
  }
  set tabScopes(scopes: Record<string, ScopeSetting>) {
    this.session.filters.tabScopes = scopes;
  }
  /** The widths of table columns the user dragged, by table kind and column. */
  get columns(): Record<string, number> {
    return this.session.columns;
  }
  set columns(columns: Record<string, number>) {
    this.session.columns = columns;
  }
  /** The saved UI state of this window, set by the window; `null` keeps nothing. */
  saved: SavedState | null = null;
  /** Sends what the window shows to the app, to keep; `null` while nothing keeps it. */
  keepState: (() => Promise<void>) | null = null;
  /** The tabs of the saved state while the project opens: their titles show at once. */
  restoring: { title: string; kind: string; active?: boolean }[] = $state([]);
  /** The kept state was saved in the focus mode: the first picture has no tab bar. */
  restoringFocus = $state(false);
  /** The trees of the tool windows, kept while one is rebuilt (another mode) and for the saved state. */
  get trees(): Record<string, TreeSnapshot> {
    return this.session.trees;
  }
  set trees(trees: Record<string, TreeSnapshot>) {
    this.session.trees = trees;
  }
  /** The trees of the tool windows that show, by tool window id: their state now. */
  readonly treeModels = new Map<string, { snapshot(): TreeSnapshot }>();
  /** How far each tab bar is scrolled, by group id (not reactive). */
  get tabScroll(): Record<string, number> {
    return this.session.tabScroll;
  }
  set tabScroll(scroll: Record<string, number>) {
    this.session.tabScroll = scroll;
  }
  /** The tab bars' ways to scroll a tab into sight; each says whether the tab is in its bar (not reactive). */
  readonly tabRevealers = new Set<(id: string) => boolean>();

  /** Scrolls the tab `id` into sight in its bar. */
  revealTab(id: string) {
    for (const reveal of this.tabRevealers) if (reveal(id)) return;
  }
  /** In a tool window in its own window: selections go to the project window instead. */
  redirectSelect: ((selection: Selection) => void) | null = null;
  /** The editor area of this window, as a target for rows dragged out of the tool windows; `null` without one. */
  editorDrop: {
    find(point: import("../drag/drag.svelte").Point): import("../drag/drag.svelte").DropTarget<TabDrop> | null;
    /** Opens `rows` at `value`: the first there, the others after it. */
    drop(value: TabDrop, rows: Selection[]): void;
  } | null = null;
  /** The folder of the Project tool window that files dragged from the Explorer would be copied into (`""`: the
   *  project folder), while they are over it. */
  dropFolder: string | null = $state(null);
  /** Opens the folders of the Project tool window down to `path` (relative with `/`) and selects it; set by it. */
  reveal: ((path: string) => void) | null = null;
  /** The window around the editors, if it has tool windows; `null` in an editor window. */
  shell: EditorShell | null = null;
  /** In an editor window: the lists of its project window. */
  remoteLists: Lists | null = null;
  /** The lists a tab of this window leads to; `null` in a tool window. */
  get lists(): Lists | null {
    return this.shell ?? this.remoteLists;
  }
  /** Documents with unsaved changes whose files changed on disk; the core kept them, `saving` asks. */
  get externallyChanged(): number[] {
    return this.session.externallyChanged;
  }
  set externallyChanged(docs: number[]) {
    this.session.externallyChanged = docs;
  }
  /** Saving and its questions. */
  get saving(): Saving {
    return this.session.saving;
  }
  /** The question whether to add declarations a change needs. */
  get declarations(): MissingDeclarations {
    return this.session.declarations;
  }
  /** The texts of the text tabs. */
  get texts(): TextBuffers {
    return this.session.texts;
  }
  /** The files with unsaved text the app was told last, one per line. */
  private textUnsaved: { session: ProjectSession; key: string; sent: Promise<void> } | null = null;
  private textUnsavedUpdate = Promise.resolve();
  /** The editor tabs, by tab id (not reactive). */
  get views(): Map<string, ViewHandle> {
    return this.session.views;
  }
  /** The input of the source editors not yet sent; saving sends it first (not reactive). */
  get inputs(): Set<SourceInput> {
    return this.session.inputs;
  }
  /** The input of each source editor, by tab id (not reactive). */
  get sourceInputs(): Map<string, SourceInput> {
    return this.session.sourceInputs;
  }
  /** The source editors, by tab id (not reactive). */
  get sources(): Map<string, import("@codemirror/view").EditorView> {
    return this.session.sources;
  }
  /** In a tool window in its own window: tabs open in the project window instead. */
  redirect: ((destination: ToolOpen) => void) | null = null;
  /** Set by a measurement to learn when patches are painted. */
  onPatched: ((timing: PatchTiming) => void) | null = null;
  /** Listeners to one kind of event; a view gives the tab it is of (`Listeners`). */
  private told<Args extends unknown[]>(): Listeners<Args> {
    return new Listeners<Args>((tab) => this.tab(tab) !== undefined);
  }
  private readonly listeners = this.told<[ModelChanged]>();
  private readonly fileListeners = this.told<[folders: string[]]>();
  private readonly indexListeners = this.told<[revision: number]>();
  private readonly nameListeners = this.told<[]>();
  private readonly orderListeners = this.told<[]>();
  private readonly importListeners = this.told<[]>();
  private readonly diagnosticListeners = this.told<[DiagnosticsChanged]>();
  private readonly languageListeners = this.told<[doc: number]>();
  private readonly colorListeners = this.told<[doc: number]>();
  private readonly rebuildListeners = this.told<[]>();
  private readonly settingsListeners = this.told<[]>();

  /** Whether the settings dialog shows, and the page it showed last. */
  settingsOpen = $state(false);
  settingsPage: string | null = null;
  /** The rule the settings dialog goes to when it opens next. */
  settingsRule: string | null = null;

  /** Opens the settings dialog at the rule `rule`. */
  editRule(rule: string) {
    this.settingsPage = "inspections";
    this.settingsRule = rule;
    this.settingsOpen = true;
  }

  /** Counts the times the window took the state of the core again after it missed an event: its views show anew. */
  resyncs = $state(0);
  /** The report of followed settings entries shown last: the state after a missed event brings it again. */
  private shownFollowed: number | null = null;
  private stream: EventStream | null = null;
  /** The revision each document changed at last, in whichever window. */
  private changedAt = new Map<number, number>();
  /** The tabs of ontologies whose files are gone that are about to ask before they close, or do. */
  private closingGone = new WeakSet<Tab>();
  /** The ontologies the app was told last that the tabs show, and when it has them. */
  private shownDocs: { session: ProjectSession; key: string } | null = null;
  private shownDocsUpdate: Promise<unknown> = Promise.resolve();
  private unlisten: (() => void)[] = [];

  /** Starts listening to the events of this window's core (each window has its own) and takes the state they start
   *  from; resolves when both are there, so that what the window asks next is not older than its events. */
  async listen(): Promise<void> {
    // The window lost the focus: its own text files and, as the core decides, the documents are saved by themselves,
    // in every window alike.
    const blur = () => {
      void this.saving.focusLost();
      this.texts.focusLost();
    };
    globalThis.addEventListener("blur", blur);
    this.unlisten.push(() => globalThis.removeEventListener("blur", blur));
    const closing = events.closeRequestedEvent(getCurrentWebviewWindow()).listen(({ payload }) => this.saving.closeRequested(payload));
    this.unlisten.push(() => void closing.then((stop) => stop()));
    const settling = events.settleRequestedEvent(getCurrentWebviewWindow()).listen(({ payload }) => void this.saving.settleRequested(payload.attempt));
    this.unlisten.push(() => void settling.then((stop) => stop()));
    const stream = new EventStream({
      event: (event) => this.coreEvent(event),
      state: (state, resync) => {
        if (state) this.tasks = state.tasks.tasks;
        if (state?.followed) this.followed(state.followed);
        if (resync) this.resync();
      },
    });
    this.stream = stream;
    this.unlisten.push($effect.root(() => {
      $effect(() => this.tellShown());
    }));
    await stream.start();
  }

  /** Stops listening. */
  stop() {
    this.stream?.stop();
    this.stream = null;
    for (const stop of this.unlisten) stop();
    this.unlisten = [];
  }

  private coreEvent(event: CoreEventKind) {
    switch (event.type) {
      case "ModelChanged":
        return this.changed(event.payload);
      case "ExternallyChanged":
        return this.externally(event.payload);
      case "AutoSaveFailed":
        return this.saving.autoSaveFailed(event.payload);
      case "FilesChanged":
        this.filesChanged(event.payload.folders, event.payload.removed);
        // A step on files that changes no document brings no other event.
        void this.loadUndo();
        return;
      case "ProjectRenamed":
        return this.renamed(event.payload.name);
      case "EntriesFollowed":
        return this.followed(event.payload);
      case "SettingsChanged":
        // What shows follows from the events the change brings (model, diagnostics, names); the undo depth trims the
        // history without one.
        void this.loadUndo();
        // No other event tells of a settings file outside the project.
        void this.session.texts.outsideChanged();
        this.settingsListeners.tell();
        return;
      case "EntityIndexReady":
        this.session.names.renew();
        this.indexListeners.tell(event.payload.revision);
        return;
      case "NamesChanged":
        this.session.names.renew();
        this.nameListeners.tell();
        return;
      case "OrderChanged":
        answersReordered();
        this.orderListeners.tell();
        return;
      case "ImportsAsked":
        this.importListeners.tell();
        return;
      case "DiagnosticsChanged":
        this.diagnosticListeners.tell(event.payload);
        return;
      case "LanguageChanged":
        this.languageListeners.tell(event.payload.doc);
        return;
      case "ProvisionalColors":
        this.colorListeners.tell(event.payload.doc);
        return;
      case "TaskProgress": {
        const progress = event.payload;
        if (progress.type === "Finished") {
          this.tasks = this.tasks.filter((t) => t.id !== progress.id);
        } else if (progress.type === "Queued" || progress.type === "Changed") {
          const status = progress.status;
          this.tasks = this.tasks.some((t) => t.id === status.id) ? this.tasks.map((t) => (t.id === status.id ? status : t)) : [...this.tasks, status];
        }
        return;
      }
    }
  }

  /** Tells the app which ontologies the tabs show, one list after the other: while a tab shows one, it stays when
   *  another program deletes its file or the settings leave it out. Source the core did not take is in a tab only. */
  private tellShown() {
    if (this.project === null) return;
    const session = this.session;
    const docs = [...new Set(this.shownTargets().flatMap((target) => (target.type === "ontology" ? [target.doc] : [])))].sort((a, b) => a - b);
    const key = docs.join(" ");
    if (this.shownDocs?.session === session && this.shownDocs.key === key) return;
    this.shownDocs = { session, key };
    this.shownDocsUpdate = this.shownDocsUpdate.then(async () => {
      if (session.alive) await call(commands.setShownDocuments(docs)).catch((err) => session.alive && this.report(err));
    });
  }

  /** What the tabs and the focus mode show. */
  private shownTargets(): TabTarget[] {
    return (this.focusTab ? [...this.tabs, this.focusTab] : this.tabs).map((tab) => tab.target);
  }

  /** The window missed an event: what it shows of the project comes from the core again. */
  private resync() {
    if (this.project === null) return;
    const session = this.session;
    void this.loadProject().then(() => {
      if (session.alive) void this.loadCurrent();
    });
    void this.loadUndo();
    session.names.renew();
    for (const target of this.shownTargets()) if (target.type === "ontology") void this.loadDocument(target.doc);
    // Which files changed is lost: the texts of the whole project are read again.
    void session.texts.filesChanged([""]);
    void session.texts.outsideChanged();
    this.rebuildListeners.tell();
    this.resyncs++;
  }

  /** Calls `listener` before the window builds its views anew (`resyncs`): what only a view holds is to be kept now.
   *  Returns the unsubscribe function. */
  onRebuild(listener: () => void, tab?: string): () => void {
    return this.rebuildListeners.add(listener, tab);
  }

  /** Calls `listener` when a settings file says something else of an option; returns the unsubscribe function. */
  onSettings(listener: () => void): () => void {
    return this.settingsListeners.add(listener);
  }

  /** Calls `listener` with the folders of the project whose entries changed; returns the unsubscribe
   *  function. */
  onFiles(listener: (folders: string[]) => void): () => void {
    return this.fileListeners.add(listener);
  }

  /** Files came, went or changed below the project folder; `removed`: the files a step of Noesis took away. */
  filesChanged(folders: string[], removed: string[]) {
    this.fileListeners.tell(folders);
    // Before the texts find their files gone: what Noesis deleted is not to be asked about.
    const session = this.session;
    void this.forgetFiles(removed).then(async () => {
      if (session.alive) await session.texts.filesChanged(folders);
      if (!session.alive) return;
      // Unsaved texts nothing shows, whose files went just now.
      for (const path of session.texts.unsaved()) if (session.texts.get(path)?.gone) this.unshown(path);
    });
  }

  /** Calls `listener` when the entity index is built; returns the unsubscribe function. */
  onIndexReady(listener: (revision: number) => void, tab?: string): () => void {
    return this.indexListeners.add(listener, tab);
  }

  /** Calls `listener` when the settings name entities in another way; returns the unsubscribe function. */
  onNames(listener: () => void, tab?: string): () => void {
    return this.nameListeners.add(listener, tab);
  }

  /** Calls `listener` when the settings order rows in another way; returns the unsubscribe function. */
  onOrder(listener: () => void, tab?: string): () => void {
    return this.orderListeners.add(listener, tab);
  }

  /** Calls `listener` when the servers of web imports said how old their copies are, or were not reached; returns the
   *  unsubscribe function. */
  onImportsAsked(listener: () => void, tab?: string): () => void {
    return this.importListeners.add(listener, tab);
  }

  /** Calls `listener` when diagnostics changed; returns the unsubscribe function. */
  onDiagnostics(listener: (event: DiagnosticsChanged) => void, tab?: string): () => void {
    return this.diagnosticListeners.add(listener, tab);
  }

  /** Calls `listener` with the document whose expressivity and profiles were computed; returns the
   *  unsubscribe function. */
  onLanguage(listener: (doc: number) => void): () => void {
    return this.languageListeners.add(listener);
  }

  /** Calls `listener` with the document being mapped whose provisional colors can be had now; returns the
   *  unsubscribe function. */
  onProvisionalColors(listener: (doc: number) => void, tab?: string): () => void {
    return this.colorListeners.add(listener, tab);
  }

  /** Calls `listener` with every model change, for a view of the tab `tab` while that is open; returns the unsubscribe
   *  function. */
  subscribe(listener: Listener, tab?: string): () => void {
    return this.listeners.add(listener, tab);
  }

  private changed(event: ModelChanged) {
    if (this.rejected.length > 0) this.rejected = [];
    if (event.revision > this.revision) this.revision = event.revision;
    for (const doc of [...event.changed_docs, ...event.texts]) this.changedAt.set(doc, event.revision);
    // The core closed the project this window replaces: everything of it goes now, the new one's layout and
    // skeletons show while it opens, as in a new window.
    if (this.replacing && this.project !== null && event.documents_removed.length > 0) {
      const gone = new Set(event.documents_removed);
      if (this.project.documents.every((d) => gone.has(d.id))) {
        this.replacing = false;
        this.reset(event.revision);
        // By its path: until the new project is open, the app holds the state of the one before.
        void this.saved?.before(this.openingPath).catch(() => {});
        return;
      }
    }
    if (event.documents_removed.length > 0) this.forget(event.documents_removed);
    if (event.label.id === EXTERNAL_CHANGE) this.external(event);
    // Written to their files: the dirty marks go.
    for (const doc of event.saved) void this.loadDocument(doc);
    this.session.names.changed(event.changed_iris);
    this.listeners.tell(event);
    // Set here or in another window of the project: every window shows the new one.
    if (event.current_ontology) {
      this.current = event.current;
      this.session.currentAt = event.revision;
      void this.loadCurrent();
    }
    void this.loadUndo();
  }

  /** Files changed on disk: what came, went or moved, and whose undo steps went. */
  private external(event: ModelChanged) {
    this.undoForgotten = event.undo_forgotten;
    const reloaded = new Set([...event.changed_docs, ...event.documents_removed]);
    this.saving.settled([...reloaded]);
    const paths = new Map(this.project?.documents.map((info) => [info.id, info.path.path]));
    // Added and moved files are named once the project knows them; each file once, also if it came and changed.
    const known = event.documents_added.length > 0 || event.documents_moved.length > 0 ? this.loadProject() : Promise.resolve();
    for (const doc of event.documents_moved) void this.loadDocument(doc);
    const session = this.session;
    void known.then(() => {
      if (!session.alive) return;
      // One whose rights changed counts as moved too, but its file is where and what it was.
      const now = new Map(this.project?.documents.map((info) => [info.id, info.path.path]));
      const moved = event.documents_moved.filter((doc) => now.get(doc) !== paths.get(doc));
      // One that left the project meanwhile has no name any more, and nothing of it was applied.
      // One that came from the web Noesis fetched itself, for an import that is new; where another went at the same time,
      // it may stand in for a file that is gone, which is a change from outside.
      const alone = event.documents_removed.length === 0;
      const web = this.project?.documents.filter((info) => alone && info.origin.type === "Web" && event.documents_added.includes(info.id));
      const fetched = new Set(web?.map((info) => info.id));
      const docs = [...new Set([...event.changed_docs, ...event.documents_added, ...moved])].filter((doc) => now.has(doc) && !fetched.has(doc));
      if (docs.length === 0 && event.undo_forgotten.length === 0) return;
      // Taken over silently (no unsaved changes) and the undo steps that went: said in the status bar.
      const named = (docs: number[]) => {
        const files = docs.map((doc) => this.fileName(doc));
        return files.length > 3 ? `${files.slice(0, 3).join(", ")} +${files.length - 3}` : files.join(", ");
      };
      // An ontology that left the project took steps of others along; no file of theirs changed.
      if (docs.length === 0) {
        this.notify({ kind: "info", text: msg("undo-steps-gone", { files: named(event.undo_forgotten) }) });
        return;
      }
      const applied = msg("merge-applied-to", { files: named(docs) });
      this.notify({ kind: "info", text: event.undo_forgotten.length > 0 ? msg("merge-undo-cleared", { what: applied }) : applied });
    });
  }

  /** Documents with unsaved changes whose files changed on disk: the user decides. */
  private externally(event: ExternallyChanged) {
    const next = new Set([...this.externallyChanged, ...event.changed.map((c) => c.doc)]);
    this.externallyChanged = [...next];
    this.saving.externally(event);
  }

  /** The project as the core has it now: its documents after files came, went or moved, and its current ontology
   *  unless a newer one is known. */
  private async loadProject() {
    const session = this.session;
    try {
      const project = await call(commands.projectInfo());
      if (session.alive && this.project !== null && project.root === this.project.root && project.revision >= this.project.revision) {
        const there = new Set(project.documents.map((d) => d.id));
        const gone = this.project.documents.map((d) => d.id).filter((doc) => !there.has(doc));
        if (gone.length > 0) this.forget(gone);
        this.adopt(project);
      }
    } catch (err) {
      this.report(err);
    }
  }

  /** Name, path and marks of `doc` anew, for its tab (after its file was saved, renamed, deleted or made again). */
  private async loadDocument(doc: number) {
    const session = this.session;
    try {
      const view = await call(commands.viewDocument(doc));
      if (session.alive) this.know([view.doc]);
    } catch {
      // Gone meanwhile: its tab closes with the event that removes it.
    }
  }

  /** What a popup with `messages` waits for, so that it shows its entities by their names from the start; `null`: they
   *  are there. */
  private namesIn(messages: Message[]): Promise<unknown> | null {
    const iris = messages.flatMap((message) => [...irisInMessage(message)]);
    const { names } = this.session;
    if (names.has(iris)) return null;
    return names.loadShortly(iris);
  }

  /** Shows `notice` as a popup. */
  notify(notice: Notice) {
    if (notice.kind === "warning" && !notice.reported) sendLog({ type: "Warning", id: noticeId(notice.text) });
    const actions = notice.action ? [{ label: notice.label ?? msg("notify-details"), run: notice.action }] : [];
    this.notifications.add(notice.kind, notice.text, actions, this.namesIn([notice.text, ...actions.map((action) => action.label)]));
  }

  /** The newest info or warning shown as a popup. */
  get notice(): Notice | null {
    const shown = this.notifications.balloons.find((n) => n.kind !== "error");
    if (!shown || shown.kind === "error") return null;
    return { kind: shown.kind, text: shown.text, action: shown.actions[0]?.run, label: shown.actions[0]?.label };
  }

  /** Closes the newest info or warning. */
  dismissNotice() {
    const shown = this.notifications.balloons.find((n) => n.kind !== "error");
    if (shown) this.notifications.dismiss(shown.id);
  }

  /** The text of the newest error shown as a popup; empty without one. */
  get error(): string {
    const shown = this.notifications.balloons.find((n) => n.kind === "error");
    return shown ? worded(shown.text) : "";
  }

  report<T>(err: Caught<T>) {
    // While the project of this window closes for another one, answers about the old one find none: that
    // is no error to show.
    if (err instanceof CoreError && err.error.code === "NoProject" && (this.opening || this.project === null)) return;
    if (err instanceof CoreError && this.declarations.ask(err.error)) return;
    const diagnostics = err instanceof CoreError ? (err.error.diagnostics ?? []) : [];
    const first = diagnostics[0];
    const message = first ? first.message : messageOf(err);
    if (err instanceof Refused && !(err instanceof CoreError)) sendLog({ type: "Refused", id: noticeId(message) });
    else logError(err, "Action");
    const shown = this.rejectedWith(diagnostics, message);
    const path = err instanceof CoreError ? (err.error.path ?? null) : null;
    if (path !== null) void this.fileFixes(shown, path);
  }

  /**
   * Says that something was refused, for `message`: the fixes of the first of `diagnostics` (its jumps and what the
   * user may decide about the refused change) and `show`, else its first location, as actions, their places marked
   * until the next change, and Copy. A refused command and refused source input both say it so.
   */
  rejectedWith(diagnostics: Diagnostic[], message: Message, show: NotificationAction | null = null): Notification {
    const first = diagnostics[0];
    this.rejected = diagnostics;
    // A refusal offers jumps and what the user may decide about the refused change; it has no fixes to preview.
    const navigate: NotificationAction[] = first
      ? first.fixes.flatMap((fix, i) =>
          fix.kind.type === "Navigate" || fix.kind.type === "AcceptReadBack" ? [{ label: fix.title, run: () => void runFix(this, first, i) }] : [],
        )
      : [];
    const place: NotificationAction[] = show
      ? [show]
      : first?.locations[0]
        ? [{ label: msg("button-show"), run: () => openLocation(this, first.locations[0], first) }]
        : [];
    // A failed copy of an error message adds no second error.
    const copy: NotificationAction = { label: msg("action-copy"), secondary: true, run: () => void copyText(withIris(message), () => {}) };
    const actions = show ? [...place, ...navigate, copy] : [...navigate, ...place, copy];
    return this.notifications.add("error", message, actions, this.namesIn([message, ...actions.map((action) => action.label)]));
  }

  /** The quick fixes of an error about the file `path`, once the core said what it is: open its document, show it in
   *  the project; before Copy. */
  private async fileFixes(shown: Notification, path: string) {
    const session = this.session;
    const root = this.project?.root ?? null;
    const shell = this.shell;
    try {
      const [target, below] = await Promise.all([
        call(commands.fileTarget(path)),
        root === null || !shell ? Promise.resolve([false]) : call(commands.pathsBelow([path], [root])),
      ]);
      if (!session.alive) return;
      const actions: NotificationAction[] = [];
      if (target.type === "Document") actions.push({ label: msg("action-open"), run: () => this.openTab({ type: "ontology", doc: target.doc }) });
      if (shell && below[0]) actions.push({ label: msg("notify-show-in-project"), run: () => shell.selectFileInProject(path) });
      // The same message again is the same notification: its actions are there already.
      const fresh = actions.filter((a) => !shown.actions.some((b) => sameMessage(b.label, a.label)));
      const at = shown.actions.findIndex((a) => a.secondary);
      const end = at < 0 ? shown.actions.length : at;
      shown.actions = [...shown.actions.slice(0, end), ...fresh, ...shown.actions.slice(end)];
    } catch {
      // Without them the message still says what happened.
    }
  }

  #language = $state<Omit<LanguageUi, "doc">>({ side: "Ontology", tab: "name", focus: null, foreground: false });
  /** What the Language tool window explains: the ontology, which goes with its project, its own axioms or its
   *  imports closure, the group to show first, and whether only the axioms of the foreground tabs count. */
  get languageUi(): LanguageUi {
    return { ...this.#language, doc: this.session.languageDoc };
  }
  set languageUi({ doc, ...shown }: LanguageUi) {
    this.session.languageDoc = doc;
    this.#language = shown;
  }
  /** Shows a tool window with the focus in it; set by the window around the editors. */
  openTool: ((id: ToolId) => void) | null = null;
  /** Explains the language of `doc` (`side`) in the Language window: a profile (`EL`)
   *  in its tab, a construct (`C`) or `null` in the tab of the name. */
  explainLanguage(doc: number, side: "Ontology" | "Closure", focus: string | null) {
    const profile = focus !== null && ["DL", "EL", "QL", "RL"].includes(focus);
    this.languageUi = { ...this.languageUi, doc, side, tab: profile ? focus : "name", focus: profile ? null : focus };
    this.openTool?.("language");
  }

  /** Problems the Problems window goes to once, the first it lists; it takes them. */
  problemGoal = $state.raw<{ ids: string[]; root: string | null } | null>(null);

  /** The filter of the Problems window by the pill the user clicked. */
  get pillFilter() {
    return this.session.pillFilter;
  }
  set pillFilter(filter) {
    this.session.pillFilter = filter;
  }

  /** Has the Problems window list exactly the problems `ids`, which the editor of `title` counts. */
  showCountedProblems(ids: string[], title: string) {
    if (!this.openTool || !ids.length) return;
    this.problemGoal = null;
    this.pillFilter = { ids: [...new Set(ids)], title };
    this.openTool("problems");
  }

  /** What the Problems window is to show, for one in a window of its own; it is no longer this window's to show. */
  takeProblems(): ToolGoal | null {
    const pill = this.pillFilter;
    const wanted = this.problemGoal;
    this.pillFilter = null;
    this.problemGoal = null;
    const root = this.project?.root;
    if (pill && root !== undefined) return { project: root, goal: { type: "Counted", ...pill } };
    return wanted && wanted.root !== null ? { project: wanted.root, goal: { type: "Problems", ids: wanted.ids } } : null;
  }

  /** The Problems window of this window shows what another one took (`takeProblems`); nothing of another project. */
  leadProblems({ project, goal }: ToolGoal) {
    if (project !== this.project?.root) return;
    if (goal.type === "Counted") {
      this.problemGoal = null;
      this.pillFilter = { ids: goal.ids, title: goal.title };
    } else if (goal.type === "Problems") {
      this.pillFilter = null;
      this.problemGoal = { ids: goal.ids, root: project };
    }
  }

  /** Leads to the Problems tool window, there to the first of the problems `ids` it lists. */
  showProblems(ids: string[] = []) {
    if (!this.openTool) return;
    this.pillFilter = null;
    this.problemGoal = ids.length > 0 ? { ids, root: this.project?.root ?? null } : null;
    this.openTool?.("problems");
  }

  /** File tabs keep their own history even while their editor is hidden. */
  fileHistories = new SvelteMap<string, { undo: () => void; redo: () => void; canUndo: boolean; canRedo: boolean }>();

  /** Walks to the next (or previous) problem of the active editor tab, a view or a source text. */
  steppers = new Map<string, (forward: boolean) => void>();
  // Both editors can stay mounted when a source has input the core has not taken.
  sourceSteppers = new Map<string, (forward: boolean) => void>();
  get problemStepper() {
    const tab = this.tab(this.active);
    return tab && (tab.mode === "source" ? this.sourceSteppers : this.steppers).get(tab.id);
  }
  stepProblem(forward: boolean): void {
    this.problemStepper?.(forward);
  }

  /** Opens the tab of `reveal.view` and has it show the place; one in the source text in its source. */
  revealProblem(reveal: Reveal) {
    if (this.redirect) {
      this.dropPlaces();
      this.redirect({ type: "Problem", reveal });
      return;
    }
    const { view } = reveal;
    this.openTab(view.type === "Entity" ? { type: "entity", iri: view.iri } : { type: "ontology", doc: view.doc }, undefined, undefined, (tab) => {
      const mode = reveal.text ? "source" : "editor";
      if (tab.mode !== mode) tab.modeBefore ??= tab.mode;
      tab.mode = mode;
      this.pendingReveal = { ...reveal, tab: tab.id };
    });
  }

  /** The display name of the project: from its settings, else the folder's. */
  projectName(): string {
    return this.project?.name || t("tool-project");
  }

  /** Names the project; empty gives the folder's name back. The new name comes as an event too. */
  async rename(name: string) {
    const session = this.session;
    try {
      const renamed = await call(commands.renameProject(name.trim() === "" ? null : name.trim()));
      if (session.alive) this.renamed(renamed);
      return session.alive;
    } catch (err) {
      if (session.alive) this.report(err);
      return false;
    }
  }

  /** Ontologies moved on disk: the settings entries that name them followed, with „Undo“, or could not. A change
   *  shown already, by its event or by the state after a missed event, is not shown again. */
  followed(event: EntriesFollowed) {
    if (event.id === this.shownFollowed) return;
    this.shownFollowed = event.id;
    const count = event.moves.length;
    const names = event.moves.slice(0, 3).map((m) => `${shownText(m.from)} → ${shownText(m.to)}`).join(", ");
    const moves: Given = count > 3 ? msg("moves-more", { moves: names, count: count - 3 }) : names;
    const token = event.token;
    if (token === null) {
      const why = event.error;
      this.notifications.add("warning", why ? msg("moves-not-followed-why", { count, moves, why }) : msg("moves-not-followed", { count, moves }));
      return;
    }
    this.notifications.add("info", msg("moves-followed", { count, moves }), [
      {
        label: msg("action-undo"),
        run: () => {
          call(commands.undoFollowed(token)).catch((err) => this.report(err));
        },
      },
    ]);
  }

  /** The project's display name changed: here, in another window of the project or on disk. */
  private renamed(name: string) {
    if (this.project !== null && this.project.name !== name) this.project = { ...this.project, name };
  }

  /** Opens a chooser beside its menu, while the session and the filter it edits are still present. */
  chooseOntologies(title: string, get: () => ScopeSetting, set: (next: ScopeSetting) => void, valid: () => boolean = () => true) {
    if (!valid()) return;
    const owner = this.dialog;
    const initial = get();
    const menu = document.elementFromPoint?.(pointer.x, pointer.y)?.closest(".menu-pop")?.getBoundingClientRect();
    const request: DialogRequest = {
      type: "chooseOntologies",
      value: {
        title, x: pointer.x, y: pointer.y, menu: menu ? { left: menu.left, right: menu.right } : null,
        get: () => owner.current === request && valid() ? get() : initial,
        set: (next) => {
          if (owner.current === request && valid()) set(next);
        },
      },
    };
    owner.replace(request);
  }

  /** What the taxonomy of tool window `tool` lists. */
  treeScope(tool: string): ScopeSetting {
    return this.session.filters.tree(tool);
  }

  /** Which axioms the editor tab `tab` shows. */
  axiomsScope(tab: string): ScopeSetting {
    return this.session.filters.axioms(tab);
  }

  setToolScope(tool: string, setting: ScopeSetting) {
    this.session.filters.setTool(tool, setting);
  }

  setTabScope(tab: string, setting: ScopeSetting) {
    this.session.filters.setTab(tab, setting);
  }

  /** The entries that set the axiom filter of editor tab `tab`: in its menu and from the chip. */
  axiomFilterMenu(tab: string): MenuEntry[] {
    const session = this.session;
    const owner = this.tab(tab);
    const target = owner?.target;
    const valid = () => session.alive && this.session === session && owner !== undefined &&
      this.tab(tab) === owner && owner.target === target;
    const set = (next: ScopeSetting) => {
      if (valid()) session.filters.setTab(tab, next);
    };
    return scopeMenu(
      t("view-filter-axioms"),
      this.axiomsScope(tab),
      set,
      () => this.chooseOntologies(t("view-choose-held"), () => session.filters.axioms(tab), set, valid),
      this.infos().length === 0,
    );
  }

  /** The main menu sets both filters for every window and editor: their own settings go. */
  setAllScopes(setting: ScopeSetting) {
    this.session.filters.setAll(setting);
  }

  /** The short name of `doc` as its tags show it, told apart from every other document of the project: `bfo (bfo-core)` beside `bfo (bfo-2020)`. */
  ontologyName(doc: number): string {
    return this.documents.get(doc)?.name ?? uniqueNames(this.nameEntries(this.documents)).get(doc) ?? stemOf(this.fileName(doc));
  }

  /** The names of all documents of the project and of `docs`: the name views gave last, else the project's. */
  private nameEntries(docs: Map<number, DocRef>): Map<number, { name: string; path: string }> {
    const entries = new Map<number, { name: string; path: string }>();
    for (const info of this.infos()) entries.set(info.id, { name: this.session.rawNames.get(info.id) ?? (info.name || stemOf(info.path.path)), path: info.path.path });
    for (const [id, doc] of docs) entries.set(id, { name: this.session.rawNames.get(id) ?? doc.name, path: doc.path.path });
    return entries;
  }

  /** The file name of `doc`, for dialogs and messages, told apart as in `nameOfFile`. */
  fileName(doc: number): string {
    const path = this.infos().find((d) => d.id === doc)?.path ?? this.documents.get(doc)?.path;
    return path === undefined ? t("notify-document", { id: String(doc) }) : this.nameOfFile(path.relative ?? path.path);
  }

  /** The name of the file `path` (relative to the project folder, or absolute), for dialogs and messages: with as many
   *  of its folders as it takes to tell it from the other files of the project and the open texts. */
  nameOfFile(path: string): string {
    const name = fileName(path);
    const others = [...this.infos().map((d) => d.path.relative ?? d.path.path), ...this.texts.paths()];
    return toldApart([...new Set([path, ...others.filter((other) => fileName(other) === name)])], true)[0];
  }

  /** Whether the project of this window may close: every window of it agreed (saved, or its changes may go). The app
   *  asks them, this window among them, as before closing the window. */
  private async mayClose(): Promise<boolean> {
    try {
      return await call(commands.requestClose());
    } catch (err) {
      this.report(err);
      return false;
    }
  }

  /**
   * Opens the project in `path` in this window. With a project open, only with `replace` („This Window“): its windows
   * are asked about unsaved changes first, then the core closes it. `ended` hears how it ended; a failure goes to
   * `ended` instead of the error banner when there is an `ended`. The opening under way has the window until it ends:
   * another one is refused.
   */
  async open(path: string, replace = false, ended?: (outcome: OpenOutcome) => void): Promise<OpenOutcome> {
    const agreed = this.opening || !replace || this.project === null || (await this.mayClose());
    // Asked last: one can have started while the windows were asked.
    if (this.opening) {
      const outcome: OpenOutcome = { type: "kept" };
      this.notify({ kind: "warning", text: msg("notify-still-opening", { name: fileName(this.openingPath ?? "") }) });
      ended?.(outcome);
      return outcome;
    }
    if (!agreed) {
      const outcome: OpenOutcome = { type: "stayed" };
      ended?.(outcome);
      return outcome;
    }
    this.notifications.dismissAll("error");
    this.opening = true;
    this.openingPath = path;
    const replaced = replace && this.project !== null;
    this.replacing = replaced;
    let outcome: OpenOutcome;
    try {
      // The saved layout stands before the project is there.
      if (this.project === null) await this.saved?.before(path).catch(() => {});
      // The windows agreed: what is unsaved may go.
      const project = await call(commands.openProject(path, replace, true, systemLanguages()));
      if (project === null) {
        outcome = { type: "elsewhere" };
      } else {
        if (this.project !== null) this.reset(project.revision);
        this.adopt(project);
        // Reading ahead may have failed, or the file changed since: what the app holds counts.
        await this.saved?.before(null).catch(() => {});
        const restored = (await this.saved?.after().catch(() => false)) ?? false;
        this.restoring = [];
        this.restoringFocus = false;
        const first = project.current ?? project.documents[0]?.id ?? null;
        if (!restored && first !== null) this.openTab({ type: "ontology", doc: first });
        await this.loadUndo();
        outcome = { type: "opened" };
      }
    } catch (err) {
      const code = err instanceof CoreError ? err.error.code : null;
      const cancelled = code === "Cancelled";
      // Replacing closed the project before, unless the core stopped ahead of that.
      const kept = code === "AlreadyOpen" || code === "UnsavedChanges" || (replaced && !cancelled && (await this.stillOpen()));
      if (replace && !kept) this.reset(this.revision);
      outcome = cancelled ? { type: "cancelled" } : kept ? { type: "kept" } : { type: "failed", message: messageOf(err) };
      if (!ended || outcome.type === "kept") this.report(err);
    } finally {
      this.opening = false;
      this.openingPath = null;
      this.replacing = false;
      this.restoring = [];
      this.restoringFocus = false;
    }
    ended?.(outcome);
    return outcome;
  }

  /** Whether the core still has the project this window shows. */
  private async stillOpen(): Promise<boolean> {
    const info: ProjectInfo | null = await call(commands.projectInfo()).catch(() => null);
    return info !== null && info.root === this.project?.root;
  }

  /**
   * Closes the project of this window once its windows agreed (each asks about its unsaved changes); `false` if not
   * or if the core refused. `closed` runs once it is closed.
   */
  async close(closed?: () => Promise<void>): Promise<boolean> {
    if (!(await this.mayClose())) return false;
    try {
      this.reset(await call(commands.closeProject(true)));
    } catch (err) {
      this.report(err);
      return false;
    }
    await closed?.();
    return true;
  }

  /**
   * Forgets the project after it closed at `revision`: its session ends and a new, empty one takes its place; the
   * revision stays, so revisioned undo answers older than this boundary are dropped.
   */
  private reset(revision: number) {
    this.revision = Math.max(this.revision, revision);
    const ended = this.session;
    this.session = new ProjectSession(this);
    this.session.undoState = { revision: this.revision, undo: null, redo: null, undo_len: 0, redo_len: 0 };
    ended.end();
    this.notifications.dismissAll("info");
    this.notifications.dismissAll("warning");
  }

  /** Shows `project`, which the core has open: its documents, revision and current ontology. Opening takes it this
   *  way, and so do the editor and tool windows of the project, which show it without opening it. */
  adopt(project: ProjectInfo) {
    this.project = project;
    this.revision = Math.max(this.revision, project.revision);
    if (project.revision < this.session.currentAt) return;
    this.current = project.current;
    this.session.currentAt = project.revision;
  }

  /** Forgets documents the core removed: their tabs close, and they leave the project. */
  private forget(docs: number[]) {
    const gone = new Set(docs);
    this.session.sourceNavigation.drop();
    for (const tab of [...this.tabs]) {
      if (tab.target.type !== "ontology" || !gone.has(tab.target.doc)) continue;
      this.discardSource(tab);
      this.removeUnavailableTab(tab, true);
    }
    if (this.current !== null && gone.has(this.current)) this.current = null;
    if (this.session.languageDoc !== null && gone.has(this.session.languageDoc)) this.session.languageDoc = null;
    if ([...this.documents.keys()].some((doc) => gone.has(doc))) {
      this.documents = new Map([...this.documents].filter(([doc]) => !gone.has(doc)));
    }
    // The focus mode goes back to what it showed before.
    this.forgetShown((target) => target.type === "ontology" && gone.has(target.doc));
    if (this.project?.documents.some((d) => gone.has(d.id))) {
      this.project = { ...this.project, documents: this.project.documents.filter((d) => !gone.has(d.id)) };
    }
  }

  /** The loaded documents with their origin. */
  infos(): DocumentInfo[] {
    return this.project?.documents ?? [];
  }

  async loadCurrent() {
    const session = this.session;
    try {
      const view = this.current === null ? null : await call(commands.viewDocument(this.current));
      if (view && session.alive) this.know([view.doc]);
    } catch {
      // The status bar keeps what it had.
    }
  }

  async loadUndo() {
    const session = this.session;
    if (session.project === null) return;
    const ticket = session.undoLoads.next();
    try {
      const state = await call(commands.undoState());
      if (session.alive && ticket.current && newer(this.undoState, state)) this.undoState = state;
    } catch (err) {
      if (session.alive && ticket.current) this.report(err);
    }
  }

  /** Remembers documents a view named. Documents of different files that the core names alike (two versions of one
   *  ontology share its IRI) show their file in the name, so their tags differ. */
  know(docs: DocRef[]) {
    let changed = false;
    const next = new Map(this.documents);
    for (const doc of docs) {
      const old = next.get(doc.id);
      if (
        !old ||
        this.session.rawNames.get(doc.id) !== doc.name ||
        old.path.path !== doc.path.path ||
        old.dirty !== doc.dirty ||
        old.gone !== doc.gone ||
        old.editable !== doc.editable
      ) {
        this.session.rawNames.set(doc.id, doc.name);
        next.set(doc.id, doc);
        changed = true;
      }
    }
    if (changed) {
      // Told apart from every document of the project, not only those named so far.
      const names = uniqueNames(this.nameEntries(next));
      for (const [id, doc] of next) {
        const name = names.get(id);
        if (name !== undefined && name !== doc.name) next.set(id, { ...doc, name });
      }
      this.documents = next;
    }
    for (const tab of this.focusTab ? [...this.tabs, this.focusTab] : this.tabs) {
      if (tab.target.type === "ontology") {
        const doc = next.get(tab.target.doc);
        if (doc) {
          tab.title = doc.name;
          tab.readOnly = !doc.editable;
          tab.dirty = doc.dirty;
          tab.gone = doc.gone;
        }
      }
    }
  }

  /** The color class of a document's tag: stable per document. */
  tagClass(doc: number): string {
    return `o-${(doc % 5) + 1}`;
  }

  /** Opens `target` where this window shows it; `then` gets the tab once it shows it. From the own window of a tool
   *  window it opens in the project's window, and `then` is not called. */
  openTab(target: TabTarget, title?: string, kind?: TabKind, then?: (tab: Tab) => void) {
    this.dropPlaces();
    if (this.redirect) {
      this.redirect({ type: "Tab", target: toolTargetOf(target, title, kind), line: null });
      return;
    }
    if (this.focusMode) {
      this.showFocused({ target, title, kind }, "new", then);
      return;
    }
    this.addTab(target, title, kind);
    const tab = this.tab(this.active);
    if (tab) then?.(tab);
  }

  /** In a tool window in its own window: the one tab the project window shows, for „Locate“. */
  mirrorActive(tab: Selection | null) {
    this.tabs = [];
    this.editors.reset();
    if (tab) this.addTab(tab.target, tab.title, tab.kind);
  }

  /** Opens `target`: a tab that shows it in the focused group, else in another group, becomes active; else a new tab
   *  opens in the focused group. Shown only by the preview tab, that one stays open as a tab of its own. */
  private addTab(target: TabTarget, title?: string, kind?: TabKind) {
    const key = targetKey(target);
    const focused = this.editors.group(this.editors.focused)?.tabs ?? [];
    const shows = (id: string) => this.tab(id)?.key === key;
    const existing =
      focused.find((id) => shows(id) && !this.tab(id)?.preview) ??
      this.tabs.find((t) => t.key === key && !t.preview && this.editors.groupOf(t.id))?.id ??
      focused.find(shows) ??
      this.tabs.find((t) => t.key === key && this.editors.groupOf(t.id))?.id;
    if (existing !== undefined) {
      const tab = this.tab(existing);
      if (tab?.preview) this.keepOpen(existing);
      this.editors.activate(existing);
      return;
    }
    const tab = this.newTab(target, title, kind);
    this.tabs = [...this.tabs, tab];
    this.editors.add(tab.id);
  }

  /** A free tab id for `key`: the key itself, or the key with a number for a second tab of it. */
  private freeId(key: string): string {
    const taken = (id: string) => this.tabs.some((t) => t.id === id);
    if (!taken(key)) return key;
    let n = 2;
    while (taken(`${key} (${n})`)) n += 1;
    return `${key} (${n})`;
  }

  /** A new tab of `target`, not yet in a group. */
  newTab(target: TabTarget, title?: string, kind?: TabKind): Tab {
    const doc = target.type === "ontology" ? this.documents.get(target.doc) : undefined;
    const info = target.type === "ontology" ? this.infos().find((d) => d.id === target.doc) : undefined;
    const key = targetKey(target);
    return {
      id: this.freeId(key),
      key,
      target,
      preview: false,
      mode: "editor",
      fileView: "source",
      title:
        title ??
        doc?.name ??
        (target.type === "ontology"
          ? (info === undefined ? t("kind-ontology") : stemOf(info.path.path))
          : target.type === "file"
            ? fileName(target.path)
            : (heldName(target.iri) ?? (target.iri.split(/[#/]/).pop() || target.iri))),
      kind: target.type === "file" ? "File" : (kind ?? (target.type === "ontology" ? "Ontology" : "Class")),
      readOnly: doc ? !doc.editable : false,
      dirty: doc?.dirty ?? false,
      gone: doc?.gone ?? false,
      ...(target.type === "file" ? this.textState(target.path) : {}),
      folding: folding(),
      scrollTop: 0,
      focus: null,
    };
  }

  /** What a tab shows of the state of its text file `path`. */
  private textState(path: string): { dirty: boolean; gone: boolean } {
    const buffer = this.texts.get(path);
    return { dirty: buffer?.dirty ?? false, gone: buffer?.gone ?? false };
  }

  /** The active tab of the focused editor group; in the focus mode the tab it shows. */
  get active(): string | null {
    return this.focusMode ? (this.focusTab?.id ?? null) : this.editors.active;
  }

  /** Activates a tab, in whichever group it is. */
  set active(id: string | null) {
    if (id === null) return;
    if (id !== this.active) this.dropPlaces();
    this.editors.activate(id);
  }

  /** The user went to the editor group `group`. */
  focusGroup(group: string) {
    if (group !== this.editors.focused) this.dropPlaces();
    this.editors.focus(group);
  }

  /** Activates a tab the user chose by hand: its entity kind is what „+“ of the Entities tool window makes next
   *. */
  pickTab(id: string) {
    this.active = id;
    const kind = this.tab(id)?.kind;
    if (kind !== undefined && kind !== "Ontology" && kind !== "File") this.lastKind = kind;
  }

  /** Closes a tab after checking its local text. Remembered tabs can be reopened. */
  closeTab(id: string, remember = true) {
    const tab = this.tab(id);
    if (!tab || this.focusTab === tab) return;
    this.closeTabNow(id, remember);
  }

  /** Waits for pending input and offers one decision for all affected editors. The caller
   *  commits the permit immediately before changing ownership, possibly after a transfer. */
  private leaveSource(
    tabs: Tab[],
    action: SourceLeaveAction,
    proceed: (commit: () => boolean) => void,
    valid: () => boolean = () => true,
    cancel: () => void = () => {},
  ) {
    const session = this.session;
    const sources = tabs.map((tab) => {
      const queue = session.sourceInputs.get(tab.id);
      return { tab, target: tab.target, queue, mark: queue?.inputMark };
    });
    const current = () =>
      session.alive && this.session === session && valid() &&
      sources.every(({ tab, target, queue, mark }) => {
        const mounted = session.sourceInputs.get(tab.id);
        return this.tab(tab.id) === tab && tab.target === target && queue?.inputMark === mark &&
          (mounted === queue || (mounted === undefined && queue?.drained()));
      });
    const ready = () => {
      if (!current()) {
        cancel();
        return;
      }
      const held = sources.filter(({ queue }) => queue?.holdsUntaken());
      let used = false;
      const readyToLeave = () => current() && !sources.some(({ queue }) => queue?.hasPending());
      const allow = () => {
        if (!readyToLeave()) {
          cancel();
          return;
        }
        proceed(() => {
          if (used || !readyToLeave()) return false;
          used = true;
          for (const { tab, queue } of held) {
            if (queue?.holdsUntaken()) this.discardSource(tab);
          }
          return true;
        });
      };
      if (held.length === 0) allow();
      else session.saving.show({
        type: "closeUntaken",
        action,
        docs: [...new Set(held.flatMap(({ queue }) => queue ? [queue.doc] : []))],
        proceed: allow,
        cancel,
      });
    };
    const pending = sources.flatMap(({ queue }) => queue?.hasPending() ? [queue] : []);
    if (pending.length === 0) {
      ready();
      return;
    }
    const settled = session.settle({ editors: pending });
    void Promise.race([settled.then(() => true), session.ended.then(() => false)])
      .then((completed) => completed ? ready() : cancel());
  }

  private holdsUntaken(id: string): boolean {
    return this.sourceInputs.get(id)?.holdsUntaken() ?? false;
  }

  private discardSource(tab: Tab) {
    const queue = this.sourceInputs.get(tab.id);
    if (!queue) return;
    const discarded = queue.hasPending() || queue.holdsUntaken();
    queue.end();
    this.inputs.delete(queue);
    this.sourceInputs.delete(tab.id);
    tab.sourceBusy = false;
    tab.untaken = false;
    tab.sourceMount = {};
    if (discarded) this.notify({ kind: "warning", text: msg("notify-input-discarded", { input: this.fileName(queue.doc) }) });
    this.textsChanged();
  }

  /** The ontology of `target` if its file is gone: with its last tab it leaves the project. */
  private goneOntology(target: TabTarget): DocRef | null {
    const doc = target.type === "ontology" ? this.documents.get(target.doc) : undefined;
    return doc?.gone ? doc : null;
  }

  /** Closes `tab`, which shows the ontology `doc` whose file is gone: asks first, unless another window shows it too.
   *  Closed without saving, the ontology goes with its changes; not if another window shows it by the time of the
   *  answer, or changed it since the question: then the tab stays. While one attempt waits, another does nothing. */
  private async closeGone(tab: Tab, doc: DocRef, close: () => void) {
    if (this.closingGone.has(tab)) return;
    this.closingGone.add(tab);
    const over = () => void this.closingGone.delete(tab);
    const session = this.session;
    const stays = () => session.alive && this.tab(tab.id) === tab && this.focusTab !== tab;
    const elsewhere = () => commands.documentShownElsewhere(doc.id).catch(() => false);
    // What was typed right before belongs to what the question is about.
    await session.settle({ docs: [doc.id] });
    const asked = this.knownRevision(doc.id);
    const unchanged = () => (this.changedAt.get(doc.id) ?? 0) <= asked;
    const shown = await elsewhere();
    if (!stays()) return over();
    if (shown || this.goneOntology(tab.target) === null) {
      over();
      return close();
    }
    const discard = async () => {
      try {
        await call(commands.reloadDocuments([doc.id], true));
        if (stays()) this.removeTab(tab.id, false);
      } catch (err) {
        if (session.alive) this.report(err);
      }
    };
    const answered = async (save: boolean) => {
      if (!stays()) return;
      // Saved, or there again meanwhile: an ontology like any other.
      const there = this.goneOntology(tab.target) === null;
      if (save && !(await (there ? session.saving.save([doc.id]) : session.saving.saveGone(doc.id)))) return;
      if (there || save) return stays() ? close() : undefined;
      const shownNow = await elsewhere();
      if (!stays()) return;
      if (!unchanged()) {
        this.notify({ kind: "warning", text: msg("notify-changed-meanwhile", { name: this.fileName(doc.id) }) });
        return;
      }
      if (shownNow) return close();
      this.guardTabRemoval([tab], "Close", (commit) => {
        if (commit()) void discard();
      }, undefined, () => stays() && unchanged());
    };
    session.saving.show({
      type: "closeText",
      path: doc.path.path,
      doc: doc.id,
      cancel: over,
      proceed: (save) => answered(save).finally(over),
    });
  }

  /** The latest revision of the ontology `doc` this window knows: the changes it was told of, and the text its own
   *  editors are at, which can be ahead of that. */
  private knownRevision(doc: number): number {
    const editors = [...this.session.inputs].flatMap((input) => (input.doc === doc ? [input.base] : []));
    return Math.max(this.changedAt.get(doc) ?? 0, ...editors);
  }

  /** Handles the save decision about a text file, or an ontology whose file is gone, before removing a tab. */
  private closeTabNow(id: string, remember: boolean) {
    // The tab of the focus mode closes with it.
    if (this.focusTab?.id === id) return;
    const tab = this.tab(id);
    if (!tab) return;
    const close = (valid?: () => boolean) => this.guardTabRemoval([tab], "Close", (commit) => {
      if (commit()) this.removeTab(id, remember);
    }, undefined, valid);
    if (tab.target.type !== "file") {
      const gone = remember ? this.goneOntology(tab.target) : null;
      if (gone === null || this.shows(tab.key, id)) close();
      else void this.closeGone(tab, gone, close);
      return;
    }
    const session = this.session;
    const path = tab.target.path;
    const buffer = session.texts.get(path);
    const text = buffer?.text;
    const unchanged = () => session.alive && this.tab(id) === tab && session.texts.get(path)?.text === text;
    if (remember && !this.showsFile(path, id) && buffer?.dirty) {
      session.saving.show({
        type: "closeText",
        path,
        proceed: async (save) => {
          if (!unchanged()) return;
          if (save && !(await session.texts.save(path))) return;
          close(unchanged);
        },
      });
    } else {
      close(unchanged);
    }
  }

  private guardTabRemoval(
    tabs: Tab[],
    action: SourceLeaveAction,
    proceed: (commit: () => boolean) => void,
    cancel?: () => void,
    valid: () => boolean = () => true,
  ) {
    const ids = new Set(tabs.map((tab) => tab.id));
    const remounted = this.editors.remountedWhenRemoving(ids);
    const affected = this.tabs.filter((tab) => ids.has(tab.id) || remounted.some((group) => group.tabs.includes(tab.id)));
    const root = this.editors.root;
    const members = remounted.map((group) => group.tabs);
    const placement = tabs.map((tab) => this.editors.groupOf(tab.id)?.tabs);
    this.leaveSource(affected, action, proceed, () => valid() && this.editors.root === root &&
      remounted.every((group, i) => group.tabs === members[i]) &&
      tabs.every((tab, i) => this.tab(tab.id) === tab && this.editors.groupOf(tab.id)?.tabs === placement[i]), cancel);
  }

  /**
   * Whether `err` says that the entity tab `id` showed is mentioned by no loaded document any more (its creation was
   * undone, a file changed): then the tab closes, and Reopen Closed Tab brings it back.
   */
  entityGone(id: string, err: unknown): boolean {
    if (!(err instanceof CoreError) || err.error.code !== "UnknownEntity") return false;
    this.closeTab(id);
    return true;
  }

  /** Whether a tab other than `except` (or the focus mode) shows the file `path`. */
  showsFile(path: string, except: string | null = null): boolean {
    return this.shows(targetKey({ type: "file", path }), except);
  }

  /** Whether a tab other than `except` (or the focus mode) shows what has the key `key`. */
  private shows(key: string, except: string | null = null): boolean {
    return this.tabs.some((t) => t.id !== except && t.key === key) || (this.focusTab?.key === key && this.focusTab.id !== except);
  }

  private removeTab(id: string, remember: boolean, collapse = true) {
    const tab = this.tab(id);
    if (!tab) return;
    const at = this.editors.position(id);
    if (remember && at && !tab.preview) {
      const closed: ClosedTab = {
        target: tab.target,
        title: tab.title,
        kind: tab.kind,
        mode: shownMode(tab),
        group: at.group,
        index: at.index,
        pinned: this.editors.isPinned(id),
      };
      this.closed = [...this.closed, closed].slice(-CLOSED_MAX);
    }
    if (tab.target.type === "file" && !this.showsFile(tab.target.path, id)) this.texts.release(tab.target.path);
    if (this.pendingReveal?.tab === id || this.pendingLine?.tab === id || this.pendingAnchor?.tab === id) this.dropPlaces();
    delete this.tabScopes[id];
    this.tabs = this.tabs.filter((t) => t.id !== id);
    this.editors.remove(id, collapse);
  }

  /** Removes a tab whose target is unavailable, keeping any split needed by a sibling's draft. */
  private removeUnavailableTab(tab: Tab, remember: boolean) {
    const remounted = this.editors.remountedWhenRemoving(new Set([tab.id]));
    const collapse = remounted.every((group) => group.tabs.every((id) => {
      const queue = this.sourceInputs.get(id);
      return !queue?.hasPending() && !queue?.holdsUntaken();
    }));
    this.removeTab(tab.id, remember, collapse);
  }

  /** Closes `ids` from the right to the left of their bars, so that „Reopen“ brings them back from the left, each
   *  to its place. */
  closeTabs(ids: string[]) {
    const placed = ids.map((id) => ({ id, index: this.editors.position(id)?.index ?? -1 })).sort((a, b) => b.index - a.index);
    const held: Tab[] = [];
    for (const { id } of placed) {
      const tab = this.tab(id);
      const queue = this.sourceInputs.get(id);
      if (!tab || this.focusTab === tab) continue;
      if (queue?.hasPending() || queue?.holdsUntaken()) held.push(tab);
      else this.closeTab(id);
    }
    if (held.length > 0) this.guardTabRemoval(held, "Close", (commit) => {
      if (!commit()) return;
      for (const tab of held) {
        if (this.goneOntology(tab.target)) this.closeTab(tab.id);
        else this.removeTab(tab.id, true);
      }
    });
  }

  /** Whether `closed` can open again: it is not open, and its document is still in the project. */
  private canReopen(closed: ClosedTab): boolean {
    const target = closed.target;
    if (this.tabs.some((t) => t.key === targetKey(target))) return false;
    return target.type !== "ontology" || this.infos().some((d) => d.id === target.doc);
  }

  /** Whether „Reopen Closed Tab“ would open a tab. */
  get reopenable(): boolean {
    return this.closed.some((c) => this.canReopen(c));
  }

  /** Reopen Closed Tab (Ctrl+Shift+T): the last closed tab that can open again, in its mode, in its group at its
   *  place, or in the focused group if its group is gone; pinned if it was. Returns its id. A file that is gone (or
   *  no longer opens as text) is skipped: its tab goes again, and the one closed before comes. */
  reopenClosed(): string | null {
    // Tab commands do nothing in the focus mode.
    if (this.focusMode) return null;
    const stack = [...this.closed];
    let found = stack.pop();
    while (found !== undefined && !this.canReopen(found)) found = stack.pop();
    this.closed = stack;
    if (!found) return null;
    this.dropPlaces();
    const tab = this.newTab(found.target, found.title, found.kind);
    Object.assign(tab, modeFields(found.target, found.mode));
    this.tabs = [...this.tabs, tab];
    this.editors.insert(tab.id, found.group, found.index, found.pinned);
    const target = found.target;
    if (target.type === "file") {
      const session = this.session;
      const opened = this.tab(tab.id);
      if (!opened) return tab.id;
      void session.texts.open(target.path, true).then((ok) => {
        if (ok || !session.alive || this.tab(tab.id) !== opened || session.texts.get(target.path)) return;
        this.removeUnavailableTab(opened, false);
        this.reopenClosed();
      });
    }
    return tab.id;
  }

  /** „Open to the Right“: `target` in the group right of the focused one, or in a new group
   *  there. In the focus mode, or without groups to split, as `openTab`. */
  openToTheRight(target: TabTarget, title?: string, kind?: TabKind) {
    if (this.redirect || this.focusMode) return this.openTab(target, title, kind);
    const focused = this.editors.focused;
    const right = this.editors.rightOf(focused);
    if (right !== null) {
      this.openAt(target, { group: right, index: this.editors.group(right)?.tabs.length ?? 0 }, title, kind);
    } else {
      this.changeEditorLayout([focused], "Split", () => this.openAt(target, { group: focused, side: "right" }, title, kind));
    }
  }

  /** Split Right / Split Down: a copy of tab `id` (target, mode, folding) in a new group
   *  beside its group; the tab stays. Returns the copy's id. */
  duplicateSplit(id: string, side: "right" | "bottom"): string | null {
    if (this.focusMode) return null;
    const tab = this.tab(id);
    const group = this.editors.groupOf(id);
    if (!tab || !group) return null;
    this.dropPlaces();
    let idOfCopy: string | null = null;
    this.changeEditorLayout([group.id], "Split", () => {
      const copy: Tab = {
        ...this.newTab(tab.target, tab.title, tab.kind),
        mode: tab.mode,
        fileView: tab.fileView,
        readOnly: tab.readOnly,
        dirty: tab.dirty,
        gone: tab.gone,
        folding: copyFolding(tab.folding),
        scrollTop: tab.scrollTop,
      };
      this.tabs = [...this.tabs, copy];
      this.editors.split(copy.id, group.id, side);
      idOfCopy = copy.id;
    });
    return idOfCopy;
  }

  /** Protects the sources in the group branches a layout operation remounts. */
  changeEditorLayout(groups: string[], action: SourceLeaveAction, change: () => void, cancel?: () => void) {
    const root = this.editors.root;
    const members = groups.map((id) => this.editors.group(id)?.tabs);
    const tabs = this.tabs.filter((tab) => members.some((ids) => ids?.includes(tab.id)));
    this.leaveSource(tabs, action, (commit) => {
      if (commit()) change();
      else cancel?.();
    }, () => !this.focusMode && this.editors.root === root &&
      groups.every((id, i) => this.editors.group(id)?.tabs === members[i]), cancel);
  }

  /** After tab `id` came into a group (dragged, moved, dropped): if the group shows its target already, it goes up
   *  in that tab, which becomes active. */
  settle(id: string) {
    const tab = this.tab(id);
    const group = this.editors.groupOf(id);
    if (!tab || !group || tab.preview) return;
    const other = group.tabs.find((t) => t !== id && this.tab(t)?.key === tab.key && !this.tab(t)?.preview);
    if (other === undefined) return;
    this.guardTabRemoval([tab], "Move", (commit) => {
      if (!commit()) return;
      this.removeTab(id, false);
      this.editors.activate(other);
    });
  }

  /** Moves or splits a tab after checking each affected editor. */
  dropTabHere(id: string, drop: Extract<TabDrop, { type: "move" | "split" }>, moved: () => void = () => {}, cancel?: () => void) {
    const tab = this.tab(id);
    const from = this.editors.groupOf(id);
    if (!tab || !from || (drop.type === "split" && !this.editors.canSplit(id, drop.group))) {
      cancel?.();
      return;
    }
    if (drop.type === "move" && from.id === drop.group) {
      applyTabDrop(this.editors, id, drop);
      moved();
      return;
    }
    const groups = this.editors.remountedWhenRemoving(new Set([id])).map((group) => group.id);
    if (drop.type === "split") groups.push(drop.group);
    const source = this.editors.groupOf(id)?.tabs;
    const target = this.editors.group(drop.group)?.tabs;
    if (!target) {
      cancel?.();
      return;
    }
    const root = this.editors.root;
    const members = groups.map((group) => this.editors.group(group)?.tabs);
    const affected = this.tabs.filter((candidate) => candidate === tab || members.some((ids) => ids?.includes(candidate.id)));
    this.leaveSource(affected, drop.type === "split" ? "Split" : "Move", (commit) => {
      if (!commit()) {
        cancel?.();
        return;
      }
      applyTabDrop(this.editors, id, drop);
      this.settle(id);
      moved();
    }, () => !this.focusMode && this.editors.root === root && this.editors.groupOf(id)?.tabs === source &&
      this.editors.group(drop.group)?.tabs === target &&
      groups.every((group, i) => this.editors.group(group)?.tabs === members[i]), cancel);
  }

  /** Opens `target` where a drop placed it: before `index` in `group` (a tab there that shows it becomes active), or
   *  in a new group at `side` of `group`. Returns the tab's id. */
  openAt(
    target: TabTarget,
    place: { group: string; index: number } | { group: string; side: Side },
    title?: string,
    kind?: TabKind,
    mode: string = "editor",
  ): string | null {
    this.dropPlaces();
    const key = targetKey(target);
    if ("index" in place) {
      const there = this.editors.group(place.group)?.tabs.find((id) => this.tab(id)?.key === key && !this.tab(id)?.preview);
      if (there !== undefined) {
        this.editors.activate(there);
        return there;
      }
    }
    const tab = { ...this.newTab(target, title, kind), ...modeFields(target, mode) };
    this.tabs = [...this.tabs, tab];
    if ("index" in place) this.editors.insert(tab.id, place.group, place.index);
    else if (this.editors.split(tab.id, place.group, place.side) === null) this.editors.add(tab.id);
    return tab.id;
  }

  /**
   * Opens `target` where a drop placed it (`place`: in a group or beside it), else after the active tab of the
   * focused group, also if it is open in another group. Returns where the next of the same drop goes: right after it,
   * in its group, so that what is dropped together stays together.
   */
  openPlaced(target: TabTarget, place: TabDrop | null): Promise<TabDrop | null> {
    return new Promise((resolve) => this.placeDrop(place, () => resolve(this.openPlacedNow({ target }, place)), () => resolve(null)));
  }

  /** One drop may open several rows. Once permitted, all rows go into the same group together. */
  openDroppedRows(rows: Selection[], place: TabDrop) {
    this.placeDrop(place, () => {
      let next: TabDrop | null = place;
      for (const row of rows) next = this.openPlacedNow(row, next);
    });
  }

  private placeDrop(place: TabDrop | null, open: () => void, cancel?: () => void) {
    if (place?.type === "split") this.changeEditorLayout([place.group], "Split", open, cancel);
    else open();
  }

  private openPlacedNow({ target, title, kind }: Selection, place: TabDrop | null): TabDrop | null {
    let id: string | null;
    if (place?.type === "move" || place?.type === "split") {
      id = this.openAt(target, place, title, kind);
    } else {
      const group = this.editors.group(this.editors.focused) ?? this.editors.groups[0];
      const index = group.active === null ? group.tabs.length : group.tabs.indexOf(group.active) + 1;
      id = this.openAt(target, { group: group.id, index }, title, kind);
    }
    const at = id === null ? null : this.editors.position(id);
    return at ? { type: "move", group: at.group, index: at.index + 1 } : null;
  }

  /** An incoming transfer has already been accepted by the native window. When splitting
   *  would unmount a source with local input, insert the incoming tab into the existing group. */
  incomingPlace(place: Extract<TabDrop, { type: "move" | "split" }>): { group: string; index: number } | { group: string; side: Side } {
    if (place.type === "move") return place;
    const group = this.editors.group(place.group);
    if (group?.tabs.some((id) => {
      const queue = this.sourceInputs.get(id);
      return queue?.hasPending() || queue?.holdsUntaken();
    })) return { group: group.id, index: group.tabs.length };
    return place;
  }

  /** A single click on a row of Entities or Project: remembered, and the preview tab
   *  shows it; without one, it opens if the user's settings say so and no tab shows the selection yet. */
  select(target: TabTarget, title?: string, kind?: TabKind) {
    this.dropPlaces();
    if (this.redirectSelect) {
      this.redirectSelect({ target, title, kind });
      return;
    }
    const shown = { target, title, kind };
    const tab = this.focusMode ? this.focusTab : this.previewTab;
    const ticket = this.session.sourceNavigation.next();
    const mode = this.focusMode;
    const current = () => ticket.current && this.focusMode === mode && (mode ? this.focusTab : this.previewTab) === tab;
    if (tab && tab.key !== targetKey(target)) {
      this.leaveSource([tab], "Switch", (commit) => {
        if (!commit()) return;
        this.selection = shown;
        if (mode) this.showFocusedNow(shown, "new");
        else this.retarget(tab, shown);
      }, current);
    } else {
      this.selection = shown;
      if (mode) this.showFocusedNow(shown, "new");
      else if (!tab && uiSettings.current?.previewOnSelect && !this.tabs.some((t) => t.key === targetKey(target))) this.openPreview();
    }
  }

  /** The preview tab, if one is open. */
  get previewTab(): Tab | undefined {
    return this.tabs.find((t) => t.preview && this.editors.groupOf(t.id));
  }

  /** Open Preview Tab: shows the last selection (or what the active tab shows) in the focused group; an open one
   *  becomes active. Returns its id. */
  openPreview(): string | null {
    this.dropPlaces();
    const open = this.previewTab;
    if (open) {
      this.editors.activate(open.id);
      return open.id;
    }
    const active = this.tab(this.active);
    const shown = this.selection ?? (active ? { target: active.target, title: active.title, kind: active.kind } : null);
    if (!shown) return null;
    const tab = { ...this.newTab(shown.target, shown.title, shown.kind), preview: true };
    // One id for whatever it shows, so that its button and view stay; a kept preview tab
    // keeps the id it had.
    tab.id = this.freeId(PREVIEW);
    this.tabs = [...this.tabs, tab];
    this.editors.add(tab.id);
    return tab.id;
  }

  /** The preview tab (or the tab of the focus mode) shows `shown` now, in the mode the user chose for it: the same tab
   *  with another target; its view loads anew, and folding, scroll position and focus start anew. */
  private retarget(preview: Tab, shown: Selection) {
    const before = preview.target;
    const next = this.newTab(shown.target, shown.title, shown.kind);
    preview.target = next.target;
    preview.key = next.key;
    preview.title = next.title;
    preview.kind = next.kind;
    preview.readOnly = next.readOnly;
    preview.dirty = next.dirty;
    preview.gone = next.gone;
    preview.folding = next.folding;
    preview.scrollTop = 0;
    preview.focus = null;
    preview.mode = preview.modeBefore ?? preview.mode;
    preview.modeBefore = undefined;
    if (before.type === "file") this.unshown(before.path);
    else if (this.goneOntology(before) && !this.shows(targetKey(before))) this.openBehind(before);
  }

  /** The text of `path` left a surface. One that nothing shows any more goes, unless it has unsaved changes: those
   *  stay for Save All and the question before closing. If its file is gone, saving would create it again, so the text
   *  gets a tab behind the others, where that can be seen and declined. */
  private unshown(path: string) {
    if (this.showsFile(path)) return;
    const buffer = this.texts.get(path);
    if (!buffer?.dirty) return this.texts.release(path);
    if (!buffer.gone && !buffer.deletedHere) return;
    this.openBehind({ type: "file", path });
  }

  /** A tab of `target` behind the others of the focused group; the active one stays. */
  private openBehind(target: TabTarget) {
    const tab = this.newTab(target);
    this.tabs = [...this.tabs, tab];
    const group = this.editors.group(this.editors.focused) ?? this.editors.groups[0];
    const active = group.active;
    this.editors.insert(tab.id, group.id, group.tabs.length);
    if (active !== null) this.editors.activate(active);
  }

  /** Enter Focus Mode: the tab bars and splits go; one surface shows what the active tab shows, in its mode,
   *  and from then on whatever is chosen last. */
  enterFocus() {
    if (this.focusMode) return;
    const ticket = this.session.sourceNavigation.next();
    const tabs = this.tabs;
    const active = this.editors.active;
    this.leaveSource(tabs, "Switch", (commit) => {
      if (commit()) this.enterFocusNow();
    }, () => ticket.current && !this.focusMode && this.tabs === tabs && this.editors.active === active);
  }

  private enterFocusNow() {
    this.dropPlaces();
    this.focusBack = [];
    this.focusForward = [];
    const active = this.tab(this.editors.active);
    if (active) {
      this.focusTab = {
        ...this.newTab(active.target, active.title, active.kind),
        id: FOCUS,
        mode: active.mode,
        fileView: active.fileView,
        modeBefore: active.modeBefore,
        folding: copyFolding(active.folding),
        scrollTop: active.scrollTop,
      };
    } else {
      this.focusTab = null;
    }
    this.focusMode = true;
  }

  /** Exit Focus Mode: what it showed last opens as a tab in the focused group, in its mode, unless that group has
   *  a tab of it already, which becomes active. */
  exitFocus(): Promise<boolean> {
    if (!this.focusMode) return Promise.resolve(true);
    const shown = this.focusTab;
    const ticket = this.session.sourceNavigation.next();
    return new Promise((resolve) => {
      this.leaveSource(shown ? [shown] : [], "Switch", (commit) => {
        if (!commit()) return resolve(false);
        this.exitFocusNow();
        resolve(true);
      }, () => ticket.current && this.focusMode && this.focusTab === shown, () => resolve(false));
    });
  }

  private exitFocusNow() {
    this.dropPlaces();
    const shown = this.focusTab;
    this.focusMode = false;
    this.focusTab = null;
    if (!shown) return;
    const group = this.editors.group(this.editors.focused) ?? this.editors.groups[0];
    const at = group.active === null ? group.tabs.length : group.tabs.indexOf(group.active) + 1;
    this.openAt(shown.target, { group: group.id, index: at }, shown.title, shown.kind, shownMode(shown));
  }

  /** Enter or Exit Focus Mode (View ▸ Focus Mode). */
  toggleFocus() {
    if (this.focusMode) void this.exitFocus();
    else this.enterFocus();
  }

  /** The focus mode shows `shown`, once nothing typed in the source it leaves would be lost; `then` gets its tab. */
  private showFocused(shown: Selection, step: "new" | "back" | "forward" = "new", then?: (tab: Tab) => void) {
    this.dropPlaces();
    const before = this.focusTab;
    const ticket = this.session.sourceNavigation.next();
    if (before?.key === targetKey(shown.target)) {
      then?.(before);
      return;
    }
    this.leaveSource(before ? [before] : [], "Switch", (commit) => {
      if (!commit()) return;
      if (step === "back") this.focusBack = this.focusBack.slice(0, -1);
      if (step === "forward") this.focusForward = this.focusForward.slice(0, -1);
      this.showFocusedNow(shown, step);
      if (this.focusTab) then?.(this.focusTab);
    }, () => ticket.current && this.focusMode && this.focusTab === before &&
      (step === "new" || (step === "back" ? this.focusBack : this.focusForward).at(-1) === shown));
  }

  private showFocusedNow(shown: Selection, step: "new" | "back" | "forward") {
    const before = this.focusTab;
    if (before?.key === targetKey(shown.target)) return;
    if (before !== null) {
      const was: Selection = { target: before.target, title: before.title, kind: before.kind };
      if (step === "back") this.focusForward = [...this.focusForward, was];
      else this.focusBack = [...this.focusBack.slice(-(FOCUS_HISTORY - 1)), was];
    }
    if (step === "new") this.focusForward = [];
    if (before === null) {
      this.focusTab = { ...this.newTab(shown.target, shown.title, shown.kind), id: FOCUS };
    } else {
      this.retarget(before, shown);
    }
  }

  /** What `gone` matches was deleted: it leaves the history of the focus mode,
   *  and if the focus mode shows it, it goes back to what it showed before (without a Go Forward to it). */
  forgetShown(gone: (target: TabTarget) => boolean) {
    this.focusBack = this.focusBack.filter((s) => !gone(s.target));
    this.focusForward = this.focusForward.filter((s) => !gone(s.target));
    const now = this.focusTab;
    if (now === null || !gone(now.target)) return;
    this.session.sourceNavigation.drop();
    this.discardSource(now);
    const previous = this.focusBack.at(-1);
    if (previous === undefined) {
      this.focusTab = null;
      return;
    }
    this.focusBack = this.focusBack.slice(0, -1);
    this.retarget(now, previous);
  }

  /** Go Back in the focus mode: what it showed before. */
  focusGoBack() {
    const previous = this.focusBack.at(-1);
    if (!this.focusMode || previous === undefined) return;
    this.showFocused(previous, "back");
  }

  /** Go Forward in the focus mode: what it showed before going back. */
  focusGoForward() {
    const next = this.focusForward.at(-1);
    if (!this.focusMode || next === undefined) return;
    this.showFocused(next, "forward");
  }

  /** Keep Tab Open: the preview tab becomes a tab of its own with what it shows; if its group shows that already,
   *  that tab becomes active and the preview tab goes. */
  keepOpen(id: string) {
    const tab = this.tab(id);
    const group = this.editors.groupOf(id);
    if (!tab?.preview || !group) return;
    const other = group.tabs.find((t) => t !== id && this.tab(t)?.key === tab.key);
    if (other !== undefined) {
      this.guardTabRemoval([tab], "Close", (commit) => {
        if (!commit()) return;
        this.removeTab(id, false);
        this.editors.activate(other);
      });
      return;
    }
    tab.preview = false;
  }

  /** Ctrl+Tab and Ctrl+Shift+Tab: the next or previous tab of the focused group. */
  cycleTab(step: 1 | -1) {
    if (this.focusMode) return;
    const tabs = this.editors.group(this.editors.focused)?.tabs ?? [];
    if (tabs.length === 0) return;
    const at = tabs.indexOf(this.active ?? "");
    this.active = tabs[(at + step + tabs.length) % tabs.length];
  }

  /** Copy IRI: an entity's IRI, an ontology's IRI; without one the status bar says so. */
  async copyIri(id: string) {
    const target = this.tab(id)?.target;
    if (target?.type === "entity") await this.copyText(target.iri);
    else if (target?.type === "ontology") await this.copyOntologyIri(target.doc);
  }

  /** Copies the IRI of the ontology of document `doc`; one without says so. */
  async copyOntologyIri(doc: number) {
    try {
      const iri = (await call(commands.viewDocument(doc))).ontology_iri;
      if (iri === null) this.notify({ kind: "info", text: msg("no-ontology-iri") });
      else await this.copyText(iri);
    } catch (err) {
      this.report(err);
    }
  }

  /** Puts `text` on the clipboard; `true` if it is there, else the failure shows as a message. */
  copyText(text: string): Promise<boolean> {
    return copyText(text, (err) => this.report(err));
  }

  /** The absolute path of `path` (relative to the project folder, or absolute), with the separator of the folder. */
  absolute(path: string): string {
    const root = this.project?.root;
    if (!root || isAbsolute(path)) return path;
    const sep = root.includes("\\") ? "\\" : "/";
    return `${root.replace(/[\\/]$/, "")}${sep}${path.split("/").join(sep)}`;
  }

  /** Opens the file `path` as a text tab; not if it does not open as text, which the status bar says. */
  async openFile(path: string, line: number | null = null, anchor: string | null = null) {
    this.dropPlaces();
    if (this.redirect) {
      this.redirect({ type: "Tab", target: { type: "File", path }, line });
      return;
    }
    const ticket = this.session.places.next();
    const session = this.session;
    const then = (tab: Tab) => {
      if (anchor !== null && showsMarkdown(tab.target)) {
        if (tab.fileView === "source") tab.fileView = "rendered";
        this.pendingAnchor = { tab: tab.id, path, anchor };
      }
      if (line === null) return;
      // The line is in the text.
      if (tab.fileView === "rendered") tab.fileView = "source";
      this.pendingLine = { tab: tab.id, path, line };
    };
    if (!(await session.texts.open(path, false, ticket)) || !ticket.current) return;
    this.openTab({ type: "file", path }, undefined, undefined, then);
    // The question before leaving a source can keep the tab from coming.
    this.unshown(path);
  }

  /** A click on a file in the Project tool window: the preview tab or the focus mode shows it as text. */
  async selectFile(path: string) {
    this.dropPlaces();
    const session = this.session;
    session.sourceNavigation.drop();
    const ticket = session.places.next();
    const opened = await session.texts.open(path, false, ticket);
    // A later selection or another project came meanwhile: this one does not select.
    if (!opened || !ticket.current) return;
    this.select({ type: "file", path });
    // Without a tab that shows it, the text goes again: one that comes later loads it.
    this.unshown(path);
  }

  /** Hold the origin only once the user has answered any question about leaving the source. */
  detach(tab: Tab, at: ScreenPoint | null = null) {
    return this.transfer(tab, (sent) => holdPage(() => call(commands.openEditorWindow([sent], at))));
  }

  /** Sends a tab after checking its local text. The origin closes only if the checked state still
   *  matches when the destination accepts it. Returns whether the tab stays at the origin. */
  transfer(tab: Tab, send: (sent: TabTransfer) => Promise<unknown>): Promise<boolean> {
    const session = this.session;
    const stays = () => session.alive && this.tab(tab.id) === tab;
    if (!stays() || this.focusTab === tab) return Promise.resolve(stays());
    return new Promise((resolve) => {
      this.guardTabRemoval([tab], "Move", async (commit) => {
        const path = tab.target.type === "file" ? tab.target.path : null;
        const buffer = path === null ? undefined : session.texts.get(path);
        if (path !== null && buffer?.writing) {
          await session.texts.waitForWrites(path);
          if (!stays() || session.texts.get(path) !== buffer) return resolve(stays());
        }
        const text = buffer?.text ?? null;
        const unsaved = path === null ? null : session.texts.unsavedOf(path);
        try {
          await send(transferOf(tab, this.session.fieldEdits, unsaved));
          if (!stays()) return resolve(false);
          // Its file may have been deleted since, and the text did not go along: it could not be read there.
          const lost = path !== null && unsaved === null && (session.texts.get(path)?.dirty ?? false);
          if (lost || (path !== null && (session.texts.get(path)?.text ?? null) !== text) || !commit()) {
            this.notify({ kind: "warning", text: msg("notify-text-changed", { name: tab.title }) });
            return resolve(true);
          }
          this.removeTab(tab.id, false);
          resolve(false);
        } catch (error) {
          if (session.alive) this.report(error);
          resolve(stays());
        }
      }, () => resolve(stays()));
    });
  }

  /** Whether a transferred tab's local text can come here without replacing a different draft of this window. */
  canReceive(opened: { target: TabTarget; unsaved: import("../api/bindings").UnsavedText | null }): boolean {
    return opened.target.type !== "file" || !opened.unsaved || this.texts.accepts(opened.target.path, opened.unsaved);
  }

  /** Adopts a transferred file's local text while preserving any draft already held in this window. */
  received(opened: { target: TabTarget; unsaved: import("../api/bindings").UnsavedText | null }): boolean {
    return opened.target.type !== "file" || !opened.unsaved || this.texts.receive(opened.target.path, opened.unsaved);
  }

  /** The tab `id` that came from another window takes over how its view stood there. */
  receivedView(id: string, view: import("../api/bindings").TabView | null | undefined) {
    const tab = this.tab(id);
    if (!tab || !view) return;
    const { fieldEdits } = this.session;
    const known = (key: string) => withIdentity(key, (axiom, mark) => fieldEdits.identity(axiom, mark, this.revision));
    tab.folding = { ...folding(), collapsed: new Set(view.collapsed ?? []), expanded: new Set((view.expanded ?? []).map(known)) };
    tab.scrollTop = view.scroll_top ?? 0;
    tab.focus = view.focus ? known(view.focus) : null;
  }

  /** The unsaved state of the texts changed: the tabs show their dot, the app knows whether closing asks. Called by
   *  the texts and the source editors' input of a session, also of one that just ended: then the new session's
   *  count. */
  textsChanged() {
    for (const tab of this.focusTab ? [...this.tabs, this.focusTab] : this.tabs) {
      if (tab.target.type === "file") Object.assign(tab, this.textState(tab.target.path));
      else if ((tab.untaken ?? false) !== this.holdsUntaken(tab.id)) tab.untaken = this.holdsUntaken(tab.id);
    }
    const unsaved = [...this.texts.unsaved(), ...this.untakenPaths()];
    const key = unsaved.join("\n");
    const session = this.session;
    if (this.textUnsaved?.session === session && this.textUnsaved.key === key) return this.textUnsaved.sent;
    const sent = this.textUnsavedUpdate.catch(() => {}).then(() => {
      if (session.alive && this.session === session) return commands.setUnsavedText(unsaved);
    });
    this.textUnsavedUpdate = sent;
    this.textUnsaved = { session, key, sent };
    void sent.catch(() => {
      if (this.textUnsaved?.sent === sent) this.textUnsaved = null;
    });
    return sent;
  }

  /** The paths of the documents whose source editors hold text the core did not take: it is in no model and no file,
   *  so closing the window or the project asks as for unsaved text. */
  untakenPaths(): string[] {
    return [...this.untakenMarks().keys()];
  }

  /** Several source editors can have independent drafts for the same document. */
  untakenMarks(): Map<string, object[]> {
    const marks = new Map<string, object[]>();
    const inputs = [...this.inputs].filter((input) => input.holdsUntaken());
    for (const doc of this.infos()) {
      const edits = inputs.filter((input) => input.doc === doc.id).map((input) => input.inputMark);
      if (edits.length) marks.set(doc.path.path, edits);
    }
    return marks;
  }

  tab(id: string | null): Tab | undefined {
    if (id !== null && this.focusTab?.id === id) return this.focusTab;
    return this.tabs.find((t) => t.id === id);
  }

  /** Switches editor and source view of the active tab, source and rendered of a Markdown file (Ctrl+Alt+E). */
  toggleMode() {
    const tab = this.tab(this.active);
    if (tab && showsMarkdown(tab.target)) this.setFileView(tab, tab.fileView === "rendered" ? "source" : "rendered");
    else if (tab) this.setMode(tab, tab.mode === "editor" ? "source" : "editor");
  }

  /** The user chooses how `tab` shows its Markdown file. */
  setFileView(tab: Tab, view: FileView) {
    this.dropPlaces();
    tab.fileView = view;
  }

  /** The user chooses the view of `tab`, which shows no file. */
  setMode(tab: Tab, mode: "editor" | "source") {
    if (tab.target.type === "file") return;
    this.dropPlaces();
    tab.mode = mode;
    tab.modeBefore = undefined;
  }

  /** Opens „Move Axioms“ for `ids`. */
  requestMove(ids: AxiomIdDto[], to: number | null = null) {
    if (ids.length > 0) this.dialog.replace({ type: "moveAxioms", value: { ids, to } });
  }

  /** Text tabs and the focus mode let go of the files `paths` (relative with `/`), which a step of Noesis took away;
   *  only changes of their own are asked about, since undoing the step brings the files back. Which of their files
   *  those are, the core says by its rule of places. */
  async forgetFiles(paths: string[]) {
    const session = this.session;
    const shown = (s: { target: TabTarget }) => (s.target.type === "file" ? [s.target.path] : []);
    const files = [
      ...new Set([
        ...[...this.tabs, ...this.focusBack, ...this.focusForward, ...(this.focusTab ? [this.focusTab] : [])].flatMap(shown),
        ...session.texts.paths(),
      ]),
    ];
    if (files.length === 0 || paths.length === 0) return;
    let below: boolean[];
    try {
      below = await call(commands.pathsBelow(files, paths));
    } catch (err) {
      if (session.alive) this.report(err);
      return;
    }
    if (!session.alive) return;
    const gone = new Set(files.filter((_, i) => below[i]));
    for (const path of gone) session.texts.deletedHere(path);
    // The focus mode first: changes only it shows get a tab, which then asks like the others.
    this.forgetShown((target) => target.type === "file" && gone.has(target.path));
    for (const path of gone) this.unshown(path);
    for (const tab of [...this.tabs]) if (tab.target.type === "file" && gone.has(tab.target.path)) this.closeTab(tab.id);
  }

  /** Opens „Delete Entities“ for `iris`, named `names`. */
  requestDelete(iris: string[], names: string[]) {
    if (this.project !== null && iris.length > 0) this.dialog.replace({ type: "deleteEntities", value: { iris, names } });
  }

  /** Opens „New Entity“ with `context`. */
  requestNewEntity(context: NewEntityContext) {
    if (this.project !== null) this.dialog.replace({ type: "newEntity", value: context });
  }

  async setCurrent(doc: number) {
    try {
      await call(
        commands.execute({
          label: msg("undo-set-current"),
          commands: [{ type: "SetCurrentOntology", doc }],
          expected: this.revision,
        }),
      );
      // `current` follows the event of the change, as in every other window: an answer that comes late cannot undo a
      // newer choice.
    } catch (err) {
      this.report(err);
    }
  }

  /** Undoes or redoes the last step, also what was typed right before: input on its way is a step of its own first.
   *  An edit the core refused stays as it is. */
  async step(which: "undo" | "redo") {
    const session = this.session;
    try {
      await session.settle();
      if (!session.alive) return;
      await session.fieldEdits.step(call(which === "undo" ? commands.undo() : commands.redo()));
    } catch (err) {
      this.report(err);
    }
  }
}

/** `entries` named so that no two are alike: a name shared by several gets after it what tells their files apart
 *  (`toldApart`): `bfo (bfo-core)`, `pizza (pizza.omn)`, `time (cache-1/content)`. */
export function uniqueNames(entries: Map<number, { name: string; path: string }>): Map<number, string> {
  const out = new Map<number, string>();
  const byName = new Map<string, number[]>();
  for (const [id, e] of entries) byName.set(e.name, [...(byName.get(e.name) ?? []), id]);
  for (const [name, ids] of byName) {
    const details = ids.length < 2 ? [name] : toldApart(ids.map((id) => entries.get(id)?.path ?? ""));
    ids.forEach((id, i) => out.set(id, details[i] === name ? name : `${name} (${details[i]})`));
  }
  return out;
}
