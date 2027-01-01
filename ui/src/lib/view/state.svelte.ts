// What one view tab holds while it shows a target: the view from the core, its items, the rows asked for, the patches
// it follows. Everything here belongs to the tab and ends with it; answers about an earlier target are dropped where
// they arrive.

import { tick, untrack } from "svelte";
import { SvelteSet } from "svelte/reactivity";
import { type AxiomIdDto, commands, type Message, type ModelChanged, type NestedAnnotation, type Row, type ViewRef } from "../api/bindings";
import type { coreActions } from "./context";
import { call, messageOf } from "../api/core";
import { Requests, type Ticket } from "../async/requests";
import { irisInRows } from "../names.svelte";
import type VirtualList from "../list/VirtualList.svelte";
import { openFile } from "../popup/links";
import { TabProblems } from "../problems/problems.svelte";
import { Selection } from "../select/selection.svelte";
import { EXTERNAL_CHANGE, type Tab, type Workspace } from "../shell/workspace.svelte";
import { Editing } from "./editing.svelte";
import { axiomOfKey, flatten, holds, identify, keepPlace, opened, rowOf, type Item, type Opened } from "./flatten";
import type { RowInfo } from "./menus";
import { arrangeEntity, arrangeOntology, axiomKey, countRows, onlyDocuments, onlyRows, patchEntity, patchOntology, pending, rowsOf, withRows, type Arranged } from "./model";
import { TableScroll } from "./tables.svelte";

/** Above this many changed axioms a full load is cheaper than a patch. */
const PATCH_LIMIT = 200;
/** How long the view of the old target shows while the new one loads. */
export const STALE_MS = 300;
/** How long `settled` waits for a later view before it gives up waiting, and a view for the event of a change its
 *  answers know already before it loads anew. */
const SETTLE_MS = 400;
/** How many placeholders one request fills; the next ones follow with its answer. */
export const FILL = 200;

/** How long the view waits at most for a pressed button of the pointer: a row being dragged keeps it down for long. */
const PRESS_MS = 500;

/** How long a view with other annotations of an axiom waits at most for the answer to an own change of it. */
const ANSWER_MS = 2000;

/** The annotations of `list` and those in them, by their marks, in their order. */
const marksOf = (list: NestedAnnotation[]): string => list.map((one) => `${one.mark}(${marksOf(one.annotations)})`).join();

/** A row in the DOM that acts on keys and menu entries. */
export interface RowControl {
  act(what: string): void;
  menuInfo?(): RowInfo;
}

export class ViewState {

  // Raw: the view is replaced as a whole; deep proxies of 10 000 rows would cost more than a frame.
  view = $state.raw<Arranged | null>(null);
  /** The target key `view` shows. */
  shown = $state.raw<string | null>(null);
  /** Whether the view shows what the tab points at. While the view of another target is on its way, the old one shows
   *  and takes no changes. */
  readonly live = $derived.by(() => this.shown === this.tab().key);
  /** The view of the old target showed long enough: the skeleton shows until the new one is there. */
  overdue = $state(false);
  error = $state.raw<Message | null>(null);
  list: VirtualList<Item> | undefined = $state();
  /** Bumped when the folding changes; the folding sets themselves are not reactive. */
  foldVersion = $state(0);
  readonly editing = new Editing();
  /** The rows in the DOM that act on keys and menu entries, by item key. */
  readonly rows = new Map<string, RowControl>();
  /** The selected rows: rows of axioms, by item key. */
  readonly selection = new Selection();
  /** The sideways offsets of the tables, the width of their rows. */
  readonly tables: TableScroll;
  /** The problems of the view, for marks, pills and F2. */
  readonly problems = new TabProblems();
  /** The height of the list, for the room below the content. */
  listHeight = $state(0);
  /** Rows deleted with a click, by axiom (`doc:key`): they leave the list at once, before the core answers, and come
   *  back if it refuses; the patch that removes them ends it. */
  readonly removing = new SvelteSet<string>();
  /** The items in the DOM, as the list last said: a new view fills them. */
  inSight = { start: 0, end: 0 };

  /** Placeholders asked for, by axiom (`doc:key`), each once per view: a new view (a load) has the content of its
   *  first rows only again, so its placeholders are asked for anew. */
  private readonly asked = new WeakMap<Arranged["rows"], Set<string>>();
  /** The latest change told by an event. */
  private heard = 0;
  /** The latest change on disk told by an event. */
  private onDisk = 0;
  /** The changes told that the view does not have yet, with the rows they name: a patch asks for those that came or
   *  changed, so any answer brings the view up to its revision, in whatever order the answers come. */
  private behind: { revision: number; ids: AxiomIdDto[]; removed: AxiomIdDto[] }[] = [];
  /** The revision the view is right for: its own, or a later one whose changes do not concern it. */
  private through = 0;
  /** The change a load was repeated for, as it answered without it. */
  private chased = 0;
  private catchingUp: ReturnType<typeof setTimeout> | null = null;
  private filling: ReturnType<typeof setTimeout> | null = null;
  private again: ReturnType<typeof setTimeout> | null = null;
  /** The tab closed: an answer still on its way asks for nothing more. */
  private closed = false;
  /** The parts of a patch's script time while a measurement listens: flattening and the height index. */
  private parts: { flatten: number; index: number } | null = null;
  private waiters: { revision: number; done: () => void }[] = [];
  private overdueTimer: ReturnType<typeof setTimeout> | null = null;

  constructor(
    readonly ws: Workspace,
    private readonly tab: () => Tab,
  ) {
    this.tables = new TableScroll(() => ws.columns, () => ws.wideTables);
  }

  /** The tab this state is of. */
  get current(): Tab {
    return this.tab();
  }

  readonly target = $derived.by(() => this.tab().target);

  /** The view without the axioms of ontologies the filter leaves out: entity views only. */
  readonly shownView = $derived.by(() => {
    const view = this.view;
    if (!view || this.target.type !== "entity") return view;
    const setting = this.ws.axiomsScope(this.current.id);
    if (setting.mode === "Closure") return onlyRows(view, (row) => !row.provenance.outside);
    if (setting.mode === "Current") return onlyDocuments(view, this.ws.current === null ? null : new Set([this.ws.current]));
    if (setting.mode === "Chosen") return onlyDocuments(view, new Set(setting.chosen));
    return view;
  });

  /** How many axioms the filter leaves out of the view. */
  readonly hidden = $derived(this.view && this.shownView && this.shownView !== this.view ? countRows(this.view) - countRows(this.shownView) : 0);

  private readonly flat = $derived.by(() => {
    void this.foldVersion;
    const view = this.view;
    if (!view) return [];
    // A new target brings new folding; the old view keeps its own until the new view comes.
    const folding = untrack(() => this.current.folding);
    if (!this.parts) return this.withoutRemoving(flatten(this.shownView ?? view, folding, this.ws.compactEmptySections));
    const start = performance.now();
    const out = flatten(this.shownView ?? view, folding, this.ws.compactEmptySections);
    this.parts.flatten += performance.now() - start;
    return this.withoutRemoving(out);
  });

  /** The annotation of an axiom with the open field, where it stood when the field opened. */
  private opened: Opened | null = null;

  /** What the view shows, one below the other. The same list as long as nothing of it changes, whatever is edited. */
  readonly items = $derived.by(() => {
    const { flat } = this;
    const { row } = this.editing;
    if (row !== null && this.opened?.item.key === row) return keepPlace(flat, this.opened, untrack(() => this.current.folding));
    this.opened = row === null ? null : opened(flat, row);
    return flat;
  });

  /** The place of each item in `items` by its key; keys are unique in the list. */
  private readonly itemIndex = $derived(new Map(this.items.map((it, i) => [it.key, i] as const)));

  /** The place of the item `key` in `items`, `-1` if the view does not show it. */
  readonly indexOf = (key: string | null): number => (key === null ? -1 : (this.itemIndex.get(key) ?? -1));

  /**
   * The progress of the task a partial view waits for: its fraction, `null` if it cannot tell or the core has
   * not named the task yet, `undefined` while the view is complete. Of the tasks that name a document of the view, the
   * first that tells its progress: the group „Map Source Texts“ does, its tasks do not.
   */
  readonly progress = $derived.by(() => {
    if (!this.view?.partial) return undefined;
    const docs = new Set(this.view.documents.map((d) => d.id));
    const tasks = this.ws.tasks.filter((t) => t.docs.some((d) => docs.has(d)));
    return tasks.find((t) => t.progress !== null)?.progress ?? null;
  });

  /** The view the problems are of: `null` for a text tab. */
  readonly viewRef = (): ViewRef | null => {
    const target = this.target;
    return target.type === "entity" ? { type: "Entity", iri: target.iri } : target.type === "ontology" ? { type: "Ontology", doc: target.doc } : null;
  };

  /** The revision the view shows, else the workspace's. */
  readonly revision = (): number => this.view?.revision ?? this.ws.revision;

  /** `list` without the rows being deleted and what belongs to them. */
  private withoutRemoving(list: Item[]): Item[] {
    if (this.removing.size === 0) return list;
    return list.filter((it) => {
      const axiom = axiomOfKey(it.key);
      return axiom === null || !this.removing.has(axiom);
    });
  }

  /** Fills the placeholders in sight soon, once the list has settled. */
  readonly fillSoon = () => {
    if (this.filling) clearTimeout(this.filling);
    this.filling = setTimeout(() => this.fill(this.inSight.start, this.inSight.end), 30);
  };

  /** The rows of placeholders between `start` and `end` come from the core, a page at a time. */
  readonly fill = (start: number, end: number) => {
    const ref = this.viewRef();
    const view = this.view;
    if (ref === null || !view || !this.live) return;
    const of = view.rows;
    let mine = this.asked.get(of);
    if (mine === undefined) {
      mine = new Set();
      this.asked.set(of, mine);
    }
    const items = this.items;
    const wanted: AxiomIdDto[] = [];
    for (let i = Math.max(0, start - 50); i < Math.min(items.length, end + 50); i++) {
      const it = items[i];
      if (it.type !== "entry") continue;
      for (const row of rowsOf(it.entry)) {
        if (wanted.length >= FILL) break;
        if (!pending(row)) continue;
        const axiom = axiomKey(row.id);
        if (mine.has(axiom)) continue;
        mine.add(axiom);
        wanted.push(row.id);
      }
    }
    if (wanted.length === 0) return;
    void this.fetchRows(view, ref, wanted, mine);
  };

  /** A jump may need the annotation tree of a row outside the viewport. */
  async loadForJump(id: AxiomIdDto): Promise<boolean> {
    const view = this.view;
    const ref = this.viewRef();
    if (this.closed || !view || !ref || !this.live) return false;
    const row = rowOf(view, axiomKey(id));
    if (!row || !pending(row)) return true;
    await this.fetchRows(view, ref, [id]);
    return !this.closed && this.live && this.view?.rows === view.rows && view.rows.has(axiomKey(id));
  }

  private async fetchRows(view: Arranged, ref: ViewRef, wanted: AxiomIdDto[], mine?: Set<string>) {
    const of = view.rows;
    const key = this.current.key;
    const forget = () => {
      for (const id of wanted) mine?.delete(axiomKey(id));
    };
    try {
      const answer = await call(commands.viewRows(ref, wanted));
      await this.named(answer.rows);
      // Another view meanwhile asks for its own placeholders.
      if (this.closed || !this.live || !this.view || this.current.key !== key || this.view.rows !== of) return;
      this.known(answer.rows, answer.revision);
      // Of another revision than the view: asked for again, after the patch if the view is the older one.
      const at = Math.max(this.view.revision, this.through);
      if (answer.revision !== at) {
        forget();
        if (answer.revision < at) this.fillSoon();
        else this.catchUp(answer.revision);
        return;
      }
      this.view = withRows(this.view, answer.rows);
      if (wanted.length >= FILL) this.fillSoon();
    } catch {
      forget();
    }
  }

  /** The names of the entities in `rows` are there: rows that showed first and were named after would change their
   *  height in sight. */
  private named(rows: Iterable<Row>): Promise<void> {
    return this.ws.session.names.load(irisInRows(rows));
  }

  /** Whether the view waits for the field being edited, whose row a change on disk took: no other view comes before
   *  the field is left, which loads it. */
  private held(): boolean {
    return this.editing.taken !== null;
  }

  /** Whether `next`, a later view of the same target, waits for the field being edited: a change on disk, or one not
   *  told of yet, took what the field is of. */
  private holdsBack(next: Arranged): boolean {
    const { row } = this.editing;
    if (row === null || this.view === null || (next.revision <= this.heard && this.onDisk <= this.view.revision)) return false;
    if (!holds(this.view, row) || holds(next, row)) return false;
    this.editing.taken = row;
    return true;
  }

  /** `next` with the content of the row being edited, which a load brings for its first rows only: a placeholder has no
   *  field for the text. `null` if the content did not come, or came of another revision: that view must not be shown. */
  private async withEdited(next: Arranged): Promise<Arranged | null> {
    const axiom = axiomOfKey(this.editing.key);
    const row = axiom === null ? undefined : rowOf(next, axiom);
    const ref = this.viewRef();
    if (!row || !pending(row) || ref === null) return next;
    const answer = await call(commands.viewRows(ref, [row.id])).catch(() => null);
    // Left meanwhile, it asks for its content like any other.
    if (axiomOfKey(this.editing.key) !== axiom) return next;
    if (answer?.revision !== next.revision) return null;
    this.known(answer.rows, answer.revision);
    return withRows(next, answer.rows);
  }

  /** The rows `rows` of `revision` came: which annotations of theirs are the ones of rows shown before. */
  private known(rows: Iterable<Row>, revision: number) {
    const { fieldEdits } = this.ws.session;
    for (const row of rows) {
      const axiom = axiomKey(row.id);
      if (row.annotations.length > 0 && fieldEdits.hasNamed(axiom)) identify(row, (mark) => fieldEdits.identity(axiom, mark, revision));
    }
  }

  /** Before the rows `rows` of `revision` replace those shown: the answer to an own change of their annotations tells
   *  which is which, and the view can be here first; the names of their entities come; and no row moves under a pressed
   *  button, whose click would be lost or meet another row. */
  private async ready(rows: Iterable<Row>, revision: number) {
    const { fieldEdits } = this.ws.session;
    const list = [...rows];
    const named = this.named(list);
    const changed = list.filter((row) => {
      const axiom = axiomKey(row.id);
      if (!fieldEdits.awaits(axiom)) return false;
      const now = this.view?.rows.get(axiom);
      return now !== undefined && marksOf(now.annotations) !== marksOf(row.annotations);
    });
    if (changed.length > 0) {
      const late = new Promise((resolve) => setTimeout(resolve, ANSWER_MS));
      await Promise.race([fieldEdits.answered(changed.map((row) => axiomKey(row.id))), late]);
    }
    await named;
    this.known(list, revision);
    if (this.pressing !== null) await this.pressing;
  }

  /** While a button of the pointer is down in the view, until what its click does is done. */
  private pressing: Promise<void> | null = null;
  private release: (() => void) | null = null;
  /** The button is down with a key that adds to the selection: the row gets the focus before the click selects it. */
  private adding = false;

  /** A button of the pointer went down in the view. */
  readonly pressed = (event: PointerEvent) => {
    this.release?.();
    this.adding = event.ctrlKey || event.metaKey || event.shiftKey;
    this.pressing = new Promise((resolve) => {
      const events = ["pointerup", "pointercancel", "dragstart", "blur"] as const;
      const done = () => {
        clearTimeout(timer);
        for (const name of events) window.removeEventListener(name, up, true);
        if (this.release === done) {
          this.pressing = this.release = null;
          this.adding = false;
        }
        resolve();
      };
      // The click comes after the button is up.
      const up = (event: Event) => {
        // The blur of the window, not that of a field the press left.
        if (event.type !== "blur" || event.target === window) setTimeout(done, 0);
      };
      const timer = setTimeout(done, PRESS_MS);
      for (const name of events) window.addEventListener(name, up, true);
      this.release = done;
    });
  };

  /** The loads of the view: an older one brings nothing new to a view as late as its answer. */
  private readonly loads = new Requests();
  /** The jumps to problems: a newer one, or what the user does meanwhile, ends one that still waits. */
  readonly jumps = new Requests();

  /** Whether the view waits for the end of an edit to show its rows in their new order. */
  reordered = $state(false);

  /** How often the view came again for another order: a patch asked before that has its rows in the old one. */
  private orders = 0;

  /** The settings order rows in another way: the view comes again, but not under a field being edited, whose row would
   *  jump away from the user. */
  readonly reorder = () => {
    this.reordered = this.editing.row !== null;
    if (this.reordered) return;
    this.orders++;
    void this.load();
  };

  readonly load = async () => {
    if (this.closed || this.held()) return;
    const ticket = this.loads.next();
    const current = this.current;
    const key = current.key;
    const of = this.target;
    // A text tab has its own editor.
    if (of.type === "file") return;
    try {
      const next = await this.withEdited(
        of.type === "entity" ? arrangeEntity(await call(commands.viewEntity(of.iri))) : arrangeOntology(await call(commands.viewOntology(of.doc))),
      );
      // Meanwhile the tab shows something else: that load answers.
      if (next !== null) await this.ready(next.rows.values(), next.revision);
      if (this.closed || key !== current.key || this.held()) return;
      if (next === null) {
        this.loadLater();
        return;
      }
      const fresh = this.shown !== key;
      if (!fresh && this.holdsBack(next)) return;
      if (this.view === null || fresh || next.revision > this.view.revision || (ticket.current && next.revision === this.view.revision)) {
        this.view = next;
        this.viewChanged();
        // Deleted rows the new view does not have any more are done.
        for (const axiom of [...this.removing]) if (!next.rows.has(axiom)) this.removing.delete(axiom);
        this.shown = key;
        this.reached(next.revision);
        this.overdue = false;
        void this.problems.load(this.viewRef);
        this.ws.know(next.documents);
        this.update();
        // Its placeholders in sight come at once, not only on the next scroll.
        this.fillSoon();
        if (fresh) {
          await tick();
          this.list?.scrollTo(0);
        }
      }
      this.error = null;
      // A change told while this was on its way, which the answer does not have.
      if (next.revision < this.heard && this.chased < this.heard) {
        this.chased = this.heard;
        void this.load();
      }
    } catch (err) {
      if (this.closed || key !== current.key) return;
      // The entity it showed is gone: the tab closes.
      if (this.shown === key && this.ws.entityGone(current.id, err)) return;
      // A place of a problem in a file whose view does not know the entity (the analysis saw it where the view's
      // documents do not): the file shows as text instead of a view that says it is outside the project.
      const wanted = this.ws.pendingReveal;
      const target = this.target;
      if (wanted?.file && wanted.tab === current.id && target.type === "entity" && wanted.view.type === "Entity" && wanted.view.iri === target.iri && this.shown !== key) {
        this.ws.pendingReveal = null;
        this.ws.closeTab(current.id);
        openFile(this.ws, wanted.file);
        return;
      }
      this.error = messageOf(err);
    }
  };

  /** The tab shows another target now (the preview tab): its view loads, the old one shows meanwhile. */
  readonly retarget = () => {
    this.tables.offsets = {};
    this.problems.reset();
    this.selection.clear();
    this.selection.focus = null;
    this.editing.key = null;
    this.editing.taken = null;
    this.error = null;
    this.behind = [];
    const key = this.current.key;
    if (this.overdueTimer) clearTimeout(this.overdueTimer);
    this.overdueTimer = setTimeout(() => {
      if (this.shown !== key && this.current.key === key) this.overdue = true;
    }, STALE_MS);
    void this.load();
  };

  /** Title, kind and read-only of the tab from the view. */
  readonly update = () => {
    const view = this.view;
    const current = this.current;
    if (!view || this.shown !== current.key) return;
    current.title = view.head.title;
    current.kind = view.head.kind;
    if (this.target.type === "entity") current.readOnly = !view.head.editable;
  };

  /** The view is without the rows `ids`: they need not be hidden any more. */
  private gone(ids: AxiomIdDto[]) {
    for (const id of ids) this.removing.delete(axiomKey(id));
  }

  /** The view has all changes up to `revision`. */
  private reached(revision: number) {
    // The rows it no longer has are done.
    for (const change of this.behind) if (change.revision <= revision) this.gone(change.removed);
    this.behind = this.behind.filter((change) => change.revision > revision);
    this.through = Math.max(this.through, revision);
  }

  /** Loads the view anew after a moment: what it needs besides was not there. */
  private loadLater() {
    if (this.closed) return;
    if (this.again) clearTimeout(this.again);
    this.again = setTimeout(() => {
      this.again = null;
      void this.load();
    }, SETTLE_MS);
  }

  /** An answer knows the change `revision`, the view not yet: its event brings it, as a rule. Without one, the view
   *  loads anew. */
  private catchUp(revision: number) {
    if (this.catchingUp) clearTimeout(this.catchingUp);
    this.catchingUp = setTimeout(() => {
      this.catchingUp = null;
      if (this.through < revision) void this.load();
      else this.fillSoon();
    }, SETTLE_MS);
  }

  /** Asks for the view at its latest revision, with the rows of all changes it does not have yet, and takes the answer
   *  if it brings the view further and tells nothing beyond the changes told. When the answer came and the view was
   *  arranged, if it was taken. */
  private readonly advance = async (key: string): Promise<{ data: number; arranged: number } | null> => {
    const target = this.target;
    if (target.type === "file" || this.held()) return null;
    const { orders } = this;
    const asked = new Set(this.behind);
    const ids = [...new Map(this.behind.flatMap((change) => change.ids).map((id) => [axiomKey(id), id])).values()];
    const answer =
      target.type === "entity"
        ? { of: "entity" as const, patch: await call(commands.viewEntityPatch(target.iri, ids)) }
        : { of: "ontology" as const, patch: await call(commands.viewOntologyPatch(target.doc, ids)) };
    const data = performance.now();
    const revision = answer.patch.revision;
    await this.ready(answer.patch.rows, revision);
    // The load for the other order brings this change too.
    if (orders !== this.orders) return null;
    if (this.closed || !this.view || this.shown !== key || this.current.key !== key || revision < this.view.revision || this.held()) return null;
    if (revision > Math.max(this.heard, this.view.revision)) {
      this.catchUp(revision);
      return null;
    }
    // A change told since, whose rows this answer does not have: the request made for it brings both.
    if (this.behind.some((change) => change.revision <= revision && !asked.has(change))) return null;
    const next = answer.of === "entity" ? patchEntity(this.view, answer.patch) : patchOntology(this.view, answer.patch);
    if (this.holdsBack(next)) return null;
    this.parts = this.ws.onPatched ? { flatten: 0, index: 0 } : null;
    this.view = next;
    this.reached(revision);
    this.viewChanged();
    const arranged = performance.now();
    this.ws.know(answer.patch.documents);
    this.fillSoon();
    return { data, arranged };
  };

  /** Follows a model change: a patch of the rows it names, or a load for large changes. */
  readonly patch = async (event: ModelChanged, received: number) => {
    const before = Math.max(this.heard, this.view?.revision ?? 0);
    this.heard = Math.max(this.heard, event.revision);
    const external = event.label.id === EXTERNAL_CHANGE;
    if (external) this.onDisk = Math.max(this.onDisk, event.revision);
    if (!this.view) return this.load();
    // The view of the target before is still shown; the load under way brings the current state.
    const current = this.current;
    const key = current.key;
    if (this.shown !== key) return;
    // The row being edited changed on disk: the field keeps its text; the view catches up after editing.
    if (this.held()) return;
    const edited = external ? axiomOfKey(this.editing.key) : null;
    if (edited !== null && event.axioms.removed.some((id) => axiomKey(id) === edited)) {
      this.editing.taken = this.editing.row;
      return;
    }
    const ids: AxiomIdDto[] = [...event.axioms.added, ...event.axioms.replaced];
    const total = ids.length + event.axioms.removed.length;
    if (total === 0 && !event.rerender && event.texts.length === 0 && event.changed_docs.length === 0) {
      // Nothing of the view changed: it is right for this revision too, if it was for the one before.
      if (this.behind.length === 0 && Math.max(this.through, this.view.revision) >= before) this.through = event.revision;
      return;
    }
    const { removed } = event.axioms;
    if (event.revision > this.view.revision) this.behind.push({ revision: event.revision, ids, removed });
    else this.gone(removed);
    const open = this.behind.reduce((n, change) => n + change.ids.length, event.axioms.removed.length);
    if (event.rerender || open > PATCH_LIMIT) {
      await this.load();
      return;
    }
    if (this.target.type === "file") return;
    try {
      const taken = await this.advance(key);
      if (taken) await this.painted(received, taken.data, taken.arranged, total);
      this.update();
    } catch (err) {
      // An answer about the target before: the load of the one shown now is under way already.
      if (this.closed || this.shown !== key || current.key !== key) return;
      if (!this.ws.entityGone(current.id, err)) await this.load();
    }
  };

  /** The entity index is there: an entity view loaded before it named the entity without
   *  telling shared names apart; a patch without rows brings name and title. */
  readonly renamed = async () => {
    const key = this.current.key;
    if (this.target.type !== "entity" || !this.view || this.shown !== key) return;
    try {
      if (await this.advance(key)) this.update();
    } catch {
      // The entity is gone: the next model change closes the tab.
    }
  };

  /** Waits for the frame that shows the patch and reports the times to a measurement. */
  private async painted(received: number, data: number, arranged: number, axioms: number) {
    await tick();
    const updated = performance.now();
    const measured = this.parts;
    this.parts = null;
    const hook = this.ws.onPatched;
    if (!hook || !measured) return;
    // The frame with the patch is painted right after this animation frame callback; a message posted in it runs
    // after the paint.
    await new Promise<void>((resolve) =>
      requestAnimationFrame(() => {
        const channel = new MessageChannel();
        channel.port1.onmessage = () => resolve();
        channel.port2.postMessage(null);
      }),
    );
    hook({
      tab: this.current.id,
      received,
      data,
      arranged,
      flatten: measured.flatten,
      index: measured.index,
      updated,
      painted: performance.now(),
      axioms,
    });
  }

  private viewChanged() {
    const now = this.view?.revision ?? 0;
    this.waiters = this.waiters.filter((w) => (now > w.revision ? (w.done(), false) : true));
  }

  /** Resolves when the view is of a later revision than `revision`, or after a moment: the answer is not lost if the
   *  patch is. */
  readonly settled = (revision: number): Promise<void> => {
    if ((this.view?.revision ?? 0) > revision) return Promise.resolve();
    return new Promise((resolve) => {
      const waiter = {
        revision,
        done: () => {
          clearTimeout(timer);
          resolve();
        },
      };
      const timer = setTimeout(() => {
        this.waiters = this.waiters.filter((w) => w !== waiter);
        resolve();
      }, SETTLE_MS);
      this.waiters.push(waiter);
    });
  };

  /** `run` of the core's actions, with the rows it deletes gone at once; refused, they come back with the message. */
  readonly running = (run: ReturnType<typeof coreActions>["run"]): ReturnType<typeof coreActions>["run"] => {
    return async (label, list) => {
      const gone = list.flatMap((c) => (c.type === "RemoveComponent" ? [axiomKey(c.id)] : []));
      for (const axiom of gone) this.removing.add(axiom);
      const done = await run(label, list);
      if (!done) for (const axiom of gone) this.removing.delete(axiom);
      return done;
    };
  };

  /** The tab closed: nothing it waited for acts any more. */
  readonly dispose = () => {
    this.closed = true;
    this.jumps.end();
    this.release?.();
    if (this.filling) clearTimeout(this.filling);
    if (this.overdueTimer) clearTimeout(this.overdueTimer);
    if (this.catchingUp) clearTimeout(this.catchingUp);
    if (this.again) clearTimeout(this.again);
    for (const waiter of this.waiters) waiter.done();
    this.waiters = [];
  };

  /** The list built its height index in `ms`: part of a measured patch. */
  readonly indexed = (ms: number) => {
    if (this.parts) this.parts.index += ms;
  };

  /** The focus is on the item `key`: a selection it leaves ends, unless the pointer is about to add to it. */
  readonly focusOn = (key: string) => {
    if (key !== this.current.focus && !this.adding && !this.selection.has(key)) this.selection.clear();
    this.current.focus = key;
  };

  /** Focuses the item at `index`, scrolled into sight. */
  readonly focusAt = async (index: number, jump?: Ticket) => {
    const item = this.items[index];
    if (!item) return;
    this.focusOn(item.key);
    this.list?.scrollToIndex(index);
    await tick();
    if (this.closed || (jump && !jump.current)) return;
    const node = this.list?.element()?.querySelector<HTMLElement>(`[data-focus="${CSS.escape(item.key)}"]`);
    node?.focus();
  };
}
