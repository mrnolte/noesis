// What one view tab holds while it shows a target: the view from the core, its items, the rows asked for, the patches
// it follows. Everything here belongs to the tab and ends with it; answers about an earlier target are dropped where
// they arrive.

import { tick, untrack } from "svelte";
import { SvelteSet } from "svelte/reactivity";
import { commands, type AxiomIdDto, type ModelChanged, type ViewRef } from "../api/bindings";
import type { coreActions } from "./context";
import { call } from "../api/core";
import type VirtualList from "../list/VirtualList.svelte";
import { openFile } from "../popup/links";
import { TabProblems } from "../problems/problems.svelte";
import { Selection } from "../select/selection.svelte";
import { EXTERNAL_CHANGE, type Tab, type Workspace } from "../shell/workspace.svelte";
import { axiomOfKey, flatten, type Item } from "./flatten";
import type { RowInfo } from "./menus";
import { arrangeEntity, arrangeOntology, axiomKey, countRows, onlyDocuments, onlyRows, patchEntity, patchOntology, pending, withRows, type Arranged } from "./model";
import { TableScroll } from "./tables.svelte";

/** Above this many changed axioms a full load is cheaper than a patch. */
const PATCH_LIMIT = 200;
/** How long the view of the old target shows while the new one loads. */
export const STALE_MS = 300;
/** How long `settled` waits for a later view before it gives up waiting. */
const SETTLE_MS = 400;

/** A row in the DOM that acts on keys and menu entries. */
export interface RowControl {
  act(what: string): void;
  menuInfo?(): RowInfo;
}

export class ViewState {

  // Raw: the view is replaced as a whole; deep proxies of 10 000 rows would cost more than a frame.
  view = $state.raw<Arranged | null>(null);
  /** The target key `view` shows. */
  shown: string | null = null;
  /** The view of the old target showed long enough: the skeleton shows until the new one is there. */
  overdue = $state(false);
  error = $state("");
  list: VirtualList<Item> | undefined = $state();
  /** Bumped when the folding changes; the folding sets themselves are not reactive. */
  foldVersion = $state(0);
  readonly editing = $state({ key: null as string | null, outside: false });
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
  private filling: ReturnType<typeof setTimeout> | null = null;
  /** The parts of a patch's script time while a measurement listens: flattening and the height index. */
  private parts: { flatten: number; index: number } | null = null;
  private waiters: { revision: number; done: () => void }[] = [];
  private overdueTimer: ReturnType<typeof setTimeout> | null = null;

  constructor(
    readonly ws: Workspace,
    private readonly tab: () => Tab,
  ) {
    this.tables = new TableScroll(() => ws.columns);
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

  readonly items = $derived.by(() => {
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
    if (ref === null || !view) return;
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
      if (it.type !== "entry" || it.entry.type !== "row" || !pending(it.entry.row)) continue;
      const axiom = axiomKey(it.entry.row.id);
      if (mine.has(axiom)) continue;
      mine.add(axiom);
      wanted.push(it.entry.row.id);
    }
    if (wanted.length === 0) return;
    const key = this.current.key;
    const forget = () => {
      for (const id of wanted) mine.delete(axiomKey(id));
    };
    void call(commands.viewRows(ref, wanted))
      .then((answer) => {
        // Another view meanwhile asks for its own placeholders.
        if (!this.view || this.current.key !== key || this.view.rows !== of) return;
        // Older than the view: asked for again.
        if (answer.revision < this.view.revision) {
          forget();
          this.fillSoon();
          return;
        }
        this.view = withRows(this.view, answer.rows);
      })
      .catch(forget);
  };

  readonly load = async () => {
    const current = this.current;
    const key = current.key;
    const of = this.target;
    // A text tab has its own editor.
    if (of.type === "file") return;
    try {
      const next = of.type === "entity" ? arrangeEntity(await call(commands.viewEntity(of.iri))) : arrangeOntology(await call(commands.viewOntology(of.doc)));
      // Meanwhile the tab shows something else: that load answers.
      if (key !== current.key) return;
      const fresh = this.shown !== key;
      if (this.view === null || fresh || next.revision >= this.view.revision) {
        this.view = next;
        this.viewChanged();
        // Deleted rows the new view does not have any more are done.
        for (const axiom of [...this.removing]) if (!next.rows.has(axiom)) this.removing.delete(axiom);
        this.shown = key;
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
      this.error = "";
    } catch (err) {
      if (key !== current.key) return;
      // The entity it showed is gone: the tab closes.
      if (this.shown === key && this.ws.entityGone(current.id, err)) return;
      // A place of a problem in a file whose view does not know the entity (the analysis saw it where the view's
      // documents do not): the file shows as text instead of a view that says it is outside the project.
      const wanted = this.ws.pendingReveal;
      const target = this.target;
      if (wanted?.file && target.type === "entity" && wanted.view.type === "Entity" && wanted.view.iri === target.iri && this.shown !== key) {
        this.ws.pendingReveal = null;
        this.ws.closeTab(current.id);
        openFile(this.ws, wanted.file);
        return;
      }
      this.error = err instanceof Error ? err.message : String(err);
    }
  };

  /** The tab shows another target now (the preview tab): its view loads, the old one shows meanwhile. */
  readonly retarget = () => {
    this.tables.offsets = {};
    this.problems.reset();
    this.selection.clear();
    this.selection.focus = null;
    this.editing.key = null;
    this.editing.outside = false;
    this.error = "";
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

  /** Follows a model change: a patch of the rows it names, or a load for large changes. */
  readonly patch = async (event: ModelChanged, received: number) => {
    if (!this.view) return this.load();
    // The view of the target before is still shown; the load under way brings the current state.
    const current = this.current;
    const key = current.key;
    if (this.shown !== key) return;
    // The row being edited changed on disk: the field keeps its text; the view catches up after editing.
    if (this.editing.outside) return;
    const edited = event.label === EXTERNAL_CHANGE ? axiomOfKey(this.editing.key) : null;
    if (edited !== null && event.axioms.removed.some((id) => axiomKey(id) === edited)) {
      this.editing.outside = true;
      return;
    }
    const ids: AxiomIdDto[] = [...event.axioms.added, ...event.axioms.replaced];
    const total = ids.length + event.axioms.removed.length;
    if (event.rerender || total > PATCH_LIMIT) {
      await this.load();
      return;
    }
    if (total === 0 && event.texts.length === 0 && event.changed_docs.length === 0) return;
    const target = this.target;
    if (target.type === "file") return;
    try {
      if (target.type === "entity") {
        const answer = await call(commands.viewEntityPatch(target.iri, ids));
        const data = performance.now();
        if (this.view && this.shown === key && answer.revision >= this.view.revision) {
          this.parts = this.ws.onPatched ? { flatten: 0, index: 0 } : null;
          this.view = patchEntity(this.view, answer);
          this.viewChanged();
          const arranged = performance.now();
          this.ws.know(answer.documents);
          await this.painted(received, data, arranged, total);
        }
      } else {
        const answer = await call(commands.viewOntologyPatch(target.doc, ids));
        const data = performance.now();
        if (this.view && this.shown === key && answer.revision >= this.view.revision) {
          this.parts = this.ws.onPatched ? { flatten: 0, index: 0 } : null;
          this.view = patchOntology(this.view, answer);
          this.viewChanged();
          const arranged = performance.now();
          this.ws.know(answer.documents);
          await this.painted(received, data, arranged, total);
        }
      }
      this.update();
      for (const id of event.axioms.removed) this.removing.delete(axiomKey(id));
    } catch (err) {
      // An answer about the target before: the load of the one shown now is under way already.
      if (this.shown !== key || current.key !== key) return;
      if (!this.ws.entityGone(current.id, err)) await this.load();
    }
  };

  /** The entity index is there: an entity view loaded before it named the entity without
   *  telling shared names apart; a patch without rows brings name and title. */
  readonly renamed = async () => {
    const key = this.current.key;
    const target = this.target;
    if (target.type !== "entity" || !this.view || this.shown !== key) return;
    try {
      const answer = await call(commands.viewEntityPatch(target.iri, []));
      if (this.view && this.shown === key && answer.revision >= this.view.revision) {
        this.view = patchEntity(this.view, answer);
        this.update();
      }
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
    if (this.filling) clearTimeout(this.filling);
    if (this.overdueTimer) clearTimeout(this.overdueTimer);
    for (const waiter of this.waiters) waiter.done();
    this.waiters = [];
  };

  /** The list built its height index in `ms`: part of a measured patch. */
  readonly indexed = (ms: number) => {
    if (this.parts) this.parts.index += ms;
  };

  /** Focuses the item at `index`, scrolled into sight. */
  readonly focusAt = async (index: number) => {
    const item = this.items[index];
    if (!item) return;
    this.current.focus = item.key;
    this.list?.scrollToIndex(index);
    await tick();
    const node = this.list?.element()?.querySelector<HTMLElement>(`[data-focus="${CSS.escape(item.key)}"]`);
    node?.focus();
  };
}
