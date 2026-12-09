<!--
  Entity and ontology views share one virtual list. Patches preserve unchanged row objects, focus and
  editing; rerender events and large changes reload. Retargeting keeps the old content for STALE_MS.
  The title/IRI bar floats over the content, which keeps room for it.
  Folding animates insertion/removal and can reverse while closing; patches do not animate.
-->
<script lang="ts">
  import Plus from "../row/icons/Plus.svelte";
  import { onMount, tick, untrack } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import { commands, type AxiomIdDto, type EntityKindDto, type ModelChanged, type ViewRef } from "../api/bindings";
  import { call } from "../api/core";
  import VirtualList from "../list/VirtualList.svelte";
  import Characteristics from "../row/Characteristics.svelte";
  import IriLine from "../row/IriLine.svelte";
  import { shownPath } from "../row/root.svelte";
  import OntologyEntry from "../row/OntologyEntry.svelte";
  import DeclarationPills from "../row/DeclarationPills.svelte";
  import StatementRow from "../row/StatementRow.svelte";
  import TableRow from "../row/TableRow.svelte";
  import UsageRow from "../row/UsageRow.svelte";
  import { icons } from "../icons";
  import type { Tab, TabTarget, Workspace } from "../shell/workspace.svelte";
  import { coreActions, setTab } from "./context";
  import { axiomOfKey, copyFolding, estimate, flatten, focusable, touch, type Folding, type Item } from "./flatten";
  import { badgeLetter } from "../kinds";
  import { arrangeEntity, arrangeOntology, countRows, onlyDocuments, onlyRows, axiomKey, pending, typeColumn, TYPE_MIN, withRows, patchEntity, patchOntology, type Arranged, type VGroup } from "./model";
  import { EXTERNAL_CHANGE, FOCUS } from "../shell/workspace.svelte";
  import { motion } from "../shell/tabbar";
  import { everything, filters } from "../shell/scope";
  import ProgressBar from "../shell/ProgressBar.svelte";
  import Skeleton from "./Skeleton.svelte";
  import { columnKey, COLUMN_MIN, offsetAt, RAIL, TABLES, TableScroll, tableBars, widest, type TableBar, type TableSpan } from "./tables.svelte";
  import { annotationColumns, dragColumn, PROPERTY_COLUMN, TYPE_COLUMN } from "./columns";
  import ViewTools from "./ViewTools.svelte";
  import ContextMenu, { menuAt, type OpenMenu } from "../shell/ContextMenu.svelte";
  import type { MenuEntry } from "../shell/menu";
  import PickPopup, { type PickItem } from "../shell/PickPopup.svelte";
  import { followLink, openFile, openTarget } from "../popup/links";
  import type { HoverTarget } from "../popup/hover.svelte";
  import { popupContext } from "../popup/side.svelte";
  import { menuEntries, type MenuAction, type MenuTarget, type Order, type RowInfo } from "./menus";
  import { gapAt, moveStep, moveTo, ORDERED_GROUPS, orderOf, textItem } from "./reorder";
  import { followPress, startDrag } from "../drag/drag.svelte";
  import type { TextItemDto } from "../api/bindings";
  import { Selection } from "../select/selection.svelte";
  import { TabProblems } from "../problems/problems.svelte";
  import { locateInView } from "../problems/locate";
  import { anchorKey as problemKey, nextProblem } from "../problems/navigate";
  import { stripeMarks } from "../problems/stripe";
  import { runFix } from "../problems/quickfix";
  import { shortcutLetter } from "../shell/keys";

  /** Above this many changed axioms a full load is cheaper than a patch. */
  const PATCH_LIMIT = 200;
  /** How long the view of the old target shows while the new one loads. */
  const STALE_MS = 300;
  /** Duration of an animated fold. */
  const FOLD_MS = 200;
  /** Larger changes fold immediately to bound animation work. */
  const GLIDE_MAX = 1000;

  let { ws, tab: current }: { ws: Workspace; tab: Tab } = $props();

  // Raw: the view is replaced as a whole; deep proxies of 10 000 rows would cost more than a frame.
  let view = $state.raw<Arranged | null>(null);
  /** The view without the axioms of ontologies the filter leaves out: entity views only. */
  const shownView = $derived.by(() => {
    if (!view || target.type !== "entity") return view;
    const setting = ws.axiomsScope(current.id);
    if (setting.mode === "Closure") return onlyRows(view, (row) => !row.provenance.outside);
    if (setting.mode === "Current") return onlyDocuments(view, ws.current === null ? null : new Set([ws.current]));
    if (setting.mode === "Chosen") return onlyDocuments(view, new Set(setting.chosen));
    return view;
  });
  /** How many axioms the filter leaves out of the view. */
  const hidden = $derived(view && shownView && shownView !== view ? countRows(view) - countRows(shownView) : 0);
  /** The target key `view` shows. */
  let shown: string | null = null;
  /** The view of the old target showed long enough: the skeleton shows until the new one is there. */
  let overdue = $state(false);
  let error = $state("");
  let list: VirtualList<Item> | undefined = $state();
  // Bumped when the folding changes; the folding sets themselves are not reactive.
  let foldVersion = $state(0);
  const editing = $state({ key: null as string | null, outside: false });
  /** The rows in the DOM that act on keys and menu entries, by item key. */
  interface RowControl {
    act(what: string): void;
    menuInfo?(): RowInfo;
  }
  const rows = new Map<string, RowControl>();
  /** The selected rows: rows of axioms, by item key. */
  const selection = new Selection();

  // The parts of a patch's script time while a measurement listens: flattening and the height index.
  let parts: { flatten: number; index: number } | null = null;

  /** The sideways offsets of the tables, the width of their rows. */
  const tables = new TableScroll(() => ws.columns);
  /** The problems of the view, for marks, pills and F2. */
  const problems = new TabProblems();
  /** The view the problems are of: `null` for a text tab. */
  const viewRef = (): ViewRef | null => (target.type === "entity" ? { type: "Entity", iri: target.iri } : target.type === "ontology" ? { type: "Ontology", doc: target.doc } : null);
  /** The height of the list, for the room below the content. */
  let listHeight = $state(0);

  /** Rows deleted with a click, by axiom (`doc:key`): they leave the list at once, before the core answers, and come
   *  back if it refuses; the patch that removes them ends it. */
  const removing = new SvelteSet<string>();

  /** Placeholders asked for, by axiom (`doc:key`), each once per view: a new view (a load) has the content of its
   *  first rows only again, so its placeholders are asked for anew. */
  const asked = new WeakMap<Arranged["rows"], Set<string>>();
  let filling: ReturnType<typeof setTimeout> | null = null;
  /** The items in the DOM, as the list last said: a new view fills them. */
  let inSight = { start: 0, end: 0 };

  /** Fills the placeholders in sight soon, once the list has settled. */
  function fillSoon() {
    if (filling) clearTimeout(filling);
    filling = setTimeout(() => fill(inSight.start, inSight.end), 30);
  }

  /** The rows of placeholders between `start` and `end` come from the core, a page at a time. */
  function fill(start: number, end: number) {
    if (target.type === "file" || !view) return;
    const ref: ViewRef = target.type === "entity" ? { type: "Entity", iri: target.iri } : { type: "Ontology", doc: target.doc };
    const of = view.rows;
    let mine = asked.get(of);
    if (mine === undefined) {
      mine = new Set();
      asked.set(of, mine);
    }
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
    const key = current.key;
    const forget = () => {
      for (const id of wanted) mine.delete(axiomKey(id));
    };
    void call(commands.viewRows(ref, wanted))
      .then((answer) => {
        // Another view meanwhile asks for its own placeholders.
        if (!view || current.key !== key || view.rows !== of) return;
        // Older than the view: asked for again.
        if (answer.revision < view.revision) {
          forget();
          fillSoon();
          return;
        }
        view = withRows(view, answer.rows);
      })
      .catch(forget);
  }

  /** `list` without the rows being deleted and what belongs to them. */
  function withoutRemoving(list: Item[]): Item[] {
    if (removing.size === 0) return list;
    return list.filter((it) => {
      const axiom = axiomOfKey(it.key);
      return axiom === null || !removing.has(axiom);
    });
  }

  const items = $derived.by(() => {
    void foldVersion;
    if (!view) return [];
    // A new target brings new folding; the old view keeps its own until the new view comes.
    const folding = untrack(() => current.folding);
    if (!parts) return withoutRemoving(flatten(shownView ?? view, folding, ws.compactEmpty));
    const start = performance.now();
    const out = flatten(shownView ?? view, folding, ws.compactEmpty);
    parts.flatten += performance.now() - start;
    return withoutRemoving(out);
  });

  const target = $derived(current.target);

  // A new folding object from outside (rows that were open, restored once the core found them; another window): the
  // view folds again. The one it starts with is folded already.
  let foldingSeen = untrack(() => current.folding);
  $effect(() => {
    const now = current.folding;
    if (now === foldingSeen) return;
    foldingSeen = now;
    untrack(() => foldVersion++);
  });

  /** The height of the bar above the content, with its line. */
  const FLOAT = 30;
  /** The IRI line is scrolled out of sight (or folded away) and pinned: it floats above the content. */
  let stuck = $state(false);
  /** The tab is out of sight in its bar, or there is no bar (focus mode): badge and title float above the content. */
  const offBar = $derived(ws.offBar.has(current.id) || (ws.focusMode && current.id === FOCUS));
  /** The key of the item with the IRI line: an entity's first line, an ontology's IRIs in its header. */
  const anchorKey = $derived(view?.head.kind === "Ontology" ? "h:ids" : "head");
  /** The IRI line is folded away (the header is collapsed). */
  const folded = $derived(view !== null && !items.some((it) => it.key === anchorKey));
  /** The room the list keeps free at its top: the bar is there whatever the scroll position. */
  const reserve = $derived(view !== null && (offBar || (ws.pinIri && folded)) ? FLOAT : 0);
  const floating = $derived(stuck || offBar);

  // The room changed: the content stays where it is on the screen, except at the very top of the list, where it moves
  // down beneath the bar (or up again). Runs after the list took the new room, before the frame is painted.
  let reserved = 0;
  $effect(() => {
    const next = reserve;
    const by = next - reserved;
    reserved = next;
    const element = list?.element();
    if (by === 0 || !element) return;
    if (element.scrollTop > 0 || by < 0) element.scrollTop = Math.max(0, element.scrollTop + by);
    restick();
  });

  /**
   * The progress of the task a partial view waits for: its fraction, `null` if it cannot tell or the core has
   * not named the task yet, `undefined` while the view is complete. Of the tasks that name a document of the view, the
   * first that tells its progress: the group „Map Source Texts“ does, its tasks do not.
   */
  const progress = $derived.by(() => {
    if (!view?.partial) return undefined;
    const docs = new Set(view.documents.map((d) => d.id));
    const tasks = ws.tasks.filter((t) => t.docs.some((d) => docs.has(d)));
    return tasks.find((t) => t.progress !== null)?.progress ?? null;
  });

  /** The bar fades in and out, unless the system asks for reduced motion. */
  function fade(_node: HTMLElement) {
    const duration = motion() > 0 ? 120 : 0;
    return duration === 0 ? { duration } : { duration, css: (t: number) => `opacity:${t}` };
  }

  /** Whether the IRI line went beneath the top of the list or the bar there. */
  function restick() {
    const at = items.findIndex((it) => it.key === anchorKey);
    const top = list?.element()?.scrollTop ?? 0;
    const next = ws.pinIri && view !== null && (at < 0 || (list !== undefined && list.offset(at) + 2 < top + reserve));
    if (next !== stuck) stuck = next;
  }

  $effect(() => {
    void items;
    void ws.pinIri;
    void tick().then(restick);
  });

  /** A double click on the IRI above the content: the IRI line comes into sight beneath the bar, the header opens. */
  async function toIri() {
    if (view?.head.kind === "Ontology" && current.folding.collapsed.has("header")) {
      current.folding.collapsed.delete("header");
      foldVersion++;
      await tick();
    }
    await tick();
    const at = items.findIndex((it) => it.key === anchorKey);
    if (at < 0 || !list) return;
    list.scrollTo(Math.max(0, list.offset(at) - reserve));
    restick();
  }

  async function load() {
    const key = current.key;
    const of = target;
    // A text tab has its own editor.
    if (of.type === "file") return;
    try {
      const next =
        of.type === "entity"
          ? arrangeEntity(await call(commands.viewEntity(of.iri)))
          : arrangeOntology(await call(commands.viewOntology(of.doc)));
      // Meanwhile the tab shows something else: that load answers.
      if (key !== current.key) return;
      const fresh = shown !== key;
      if (view === null || fresh || next.revision >= view.revision) {
        view = next;
        viewChanged();
        // Deleted rows the new view does not have any more are done.
        for (const axiom of [...removing]) if (!next.rows.has(axiom)) removing.delete(axiom);
        shown = key;
        overdue = false;
        void problems.load(viewRef);
        ws.know(next.documents);
        update();
        // Its placeholders in sight come at once, not only on the next scroll.
        fillSoon();
        if (fresh) {
          await tick();
          list?.scrollTo(0);
        }
      }
      error = "";
    } catch (err) {
      if (key !== current.key) return;
      // The entity it showed is gone: the tab closes.
      if (shown === key && ws.entityGone(current.id, err)) return;
      // A place of a problem in a file whose view does not know the entity (the analysis saw it where the view's
      // documents do not): the file shows as text instead of a view that says it is outside the project.
      const wanted = ws.pendingReveal;
      if (wanted?.file && target.type === "entity" && wanted.view.type === "Entity" && wanted.view.iri === target.iri && shown !== key) {
        ws.pendingReveal = null;
        ws.closeTab(current.id);
        openFile(ws, wanted.file);
        return;
      }
      error = err instanceof Error ? err.message : String(err);
    }
  }

  /** The tab shows another target now (the preview tab): its view loads, the old one shows meanwhile. */
  function retarget() {
    tables.offsets = {};
    problems.reset();
    selection.clear();
    selection.focus = null;
    editing.key = null;
    editing.outside = false;
    error = "";
    const key = current.key;
    setTimeout(() => {
      if (shown !== key && current.key === key) overdue = true;
    }, STALE_MS);
    void load();
  }

  function update() {
    if (!view || shown !== current.key) return;
    current.title = view.head.title;
    current.kind = view.head.kind;
    if (target.type === "entity") current.readOnly = !view.head.editable;
  }

  async function patch(event: ModelChanged, received: number) {
    if (!view) return load();
    // The view of the target before is still shown; the load under way brings the current state.
    const key = current.key;
    if (shown !== key) return;
    // The row being edited changed on disk: the field keeps its text; the view catches up after editing.
    if (editing.outside) return;
    const edited = event.label === EXTERNAL_CHANGE ? axiomOfKey(editing.key) : null;
    if (edited !== null && event.axioms.removed.some((id) => axiomKey(id) === edited)) {
      editing.outside = true;
      return;
    }
    const ids: AxiomIdDto[] = [...event.axioms.added, ...event.axioms.replaced];
    const total = ids.length + event.axioms.removed.length;
    if (event.rerender || total > PATCH_LIMIT) {
      await load();
      return;
    }
    if (total === 0 && event.texts.length === 0 && event.changed_docs.length === 0) return;
    if (target.type === "file") return;
    try {
      if (target.type === "entity") {
        const answer = await call(commands.viewEntityPatch(target.iri, ids));
        const data = performance.now();
        if (view && shown === key && answer.revision >= view.revision) {
          parts = ws.onPatched ? { flatten: 0, index: 0 } : null;
          view = patchEntity(view, answer);
          viewChanged();
          const arranged = performance.now();
          ws.know(answer.documents);
          await painted(received, data, arranged, total);
        }
      } else {
        const answer = await call(commands.viewOntologyPatch(target.doc, ids));
        const data = performance.now();
        if (view && shown === key && answer.revision >= view.revision) {
          parts = ws.onPatched ? { flatten: 0, index: 0 } : null;
          view = patchOntology(view, answer);
          viewChanged();
          const arranged = performance.now();
          ws.know(answer.documents);
          await painted(received, data, arranged, total);
        }
      }
      update();
      for (const id of event.axioms.removed) removing.delete(axiomKey(id));
    } catch (err) {
      // An answer about the target before: the load of the one shown now is under way already.
      if (shown !== key || current.key !== key) return;
      if (!ws.entityGone(current.id, err)) await load();
    }
  }

  /** The entity index is there: an entity view loaded before it named the entity without
   *  telling shared names apart; a patch without rows brings name and title. */
  async function renamed() {
    const key = current.key;
    if (target.type !== "entity" || !view || shown !== key) return;
    try {
      const answer = await call(commands.viewEntityPatch(target.iri, []));
      if (view && shown === key && answer.revision >= view.revision) {
        view = patchEntity(view, answer);
        update();
      }
    } catch {
      // The entity is gone: the next model change closes the tab.
    }
  }

  /** Waits for the frame that shows the patch and reports the times to a measurement. */
  async function painted(received: number, data: number, arranged: number, axioms: number) {
    await tick();
    const updated = performance.now();
    const measured = parts;
    parts = null;
    const hook = ws.onPatched;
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
      tab: current.id,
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

  /** Resolves when the view is of a later revision than `revision`, or after a moment: the answer is not lost if the patch is. */
  const SETTLE_MS = 400;
  let viewWaiters: { revision: number; done: () => void }[] = [];
  function viewChanged() {
    const now = view?.revision ?? 0;
    viewWaiters = viewWaiters.filter((w) => (now > w.revision ? (w.done(), false) : true));
  }
  function settled(revision: number): Promise<void> {
    if ((view?.revision ?? 0) > revision) return Promise.resolve();
    return new Promise((resolve) => {
      const waiter = { revision, done: () => { clearTimeout(timer); resolve(); } };
      const timer = setTimeout(() => {
        viewWaiters = viewWaiters.filter((w) => w !== waiter);
        resolve();
      }, SETTLE_MS);
      viewWaiters.push(waiter);
    });
  }
  const core = coreActions(
    () => ws,
    () => view?.revision ?? ws.revision,
    settled,
  );
  const actions = {
    ...core,
    /** Deleted rows go at once; refused, they come back with the message. */
    async run(label: string, list: Parameters<typeof core.run>[1]): Promise<boolean> {
      const gone = list.flatMap((c) => (c.type === "RemoveComponent" ? [axiomKey(c.id)] : []));
      for (const axiom of gone) removing.add(axiom);
      const done = await core.run(label, list);
      if (!done) for (const axiom of gone) removing.delete(axiom);
      return done;
    },
  };
  setTab({
    get ws() {
      return ws;
    },
    get subject() {
      return target.type === "entity" ? target.iri : null;
    },
    get doc() {
      return target.type === "ontology" ? target.doc : null;
    },
    get folding() {
      return current.folding;
    },
    get focus() {
      return current.focus;
    },
    tables,
    problems,
    pillMenu: (row, element) => void openPillMenu(row, element),
    revision: () => view?.revision ?? ws.revision,
    editing,
    ...actions,
    valueTypes: (doc) => ws.session.valueTypes.get(doc, view?.revision ?? ws.revision),
    reload: () => void load(),
    toggle(key) {
      const item = items.find((it) => it.key === key);
      const group = item !== undefined && "group" in item ? item.group.id : undefined;
      // A second click while they close turns the closing back from where it is, as for titles.
      if (shutting.has(key)) {
        void glide(
          (f) => {
            f.expanded.delete(key);
            touch(f, group);
          },
          [key],
          true,
        );
        return;
      }
      void glide((f) => {
        if (f.expanded.has(key)) f.expanded.delete(key);
        else f.expanded.add(key);
        touch(f, group);
      }, [key]);
    },
    addNested(key, open) {
      if (open) {
        current.folding.addingNested.add(key);
        current.folding.expanded.add(key);
      } else current.folding.addingNested.delete(key);
      touchRow(key);
    },
    adding(id, open) {
      if (open) {
        current.folding.adding.add(id);
        current.folding.collapsed.delete(id);
      } else current.folding.adding.delete(id);
      foldVersion++;
    },
    refold: () => {
      touch(current.folding);
      foldVersion++;
    },
  });

  /** After `expanded` or `addingNested` changed for `key`: rebuilds the items of its group only. */
  function touchRow(key: string) {
    const item = items.find((it) => it.key === key);
    touch(current.folding, item !== undefined && "group" in item ? item.group.id : undefined);
    foldVersion++;
  }

  /** Sections, groups and rows that are shutting: their arrow turns at once, their rows go at the end. */
  const shutting = new SvelteSet<string>();

  /** The runs of items of `more` that `fewer` lacks, by place in `more`. */
  function runs(fewer: Item[], more: Item[]): { start: number; count: number }[] {
    const out: { start: number; count: number }[] = [];
    let j = 0;
    for (let i = 0; i < more.length; i++) {
      if (j < fewer.length && fewer[j].key === more[i].key) {
        j++;
        continue;
      }
      const last = out.at(-1);
      if (last && last.start + last.count === i) last.count++;
      else out.push({ start: i, count: 1 });
    }
    return out;
  }

  /**
   * Changes the folding with `change`, gliding the parts it opens or shuts (`marks`: what turns its arrow). Shutting
   * glides first and folds at the end; a click on a part that is shutting (`back`) turns it around. Without motion
   * (reduced motion, tests) at once.
   */
  async function glide(change: (f: Folding) => void, marks: string[], back = false, collapsedOnly = false) {
    const duration = motion() > 0 ? FOLD_MS : 0;
    // What a fold that ends later still belongs to: not to the next target of the tab, nor to a list that is gone.
    const key = current.key;
    if (!list || !view || duration === 0) {
      change(current.folding);
      foldVersion++;
      return;
    }
    const future = copyFolding(current.folding, collapsedOnly);
    change(future);
    const next = flatten(shownView ?? view, future, ws.compactEmpty);
    const before = items;
    // Long parts fold at once: ChEBI's 43 000 general class axioms.
    if (Math.abs(next.length - before.length) > GLIDE_MAX) {
      for (const mark of marks) shutting.delete(mark);
      list.fold([], true, 0);
      change(current.folding);
      foldVersion++;
      return;
    }
    if (back) {
      for (const mark of marks) shutting.delete(mark);
      await list.fold(runs(next, before), true, duration);
    } else if (next.length >= before.length) {
      change(current.folding);
      foldVersion++;
      await tick();
      if (list) await list.fold(runs(before, items), true, duration);
    } else {
      for (const mark of marks) shutting.add(mark);
      const open = await list.fold(runs(next, before), false, duration);
      if (open === null || current.key !== key) {
        for (const mark of marks) shutting.delete(mark);
        return;
      }
      if (open) return;
      for (const mark of marks) shutting.delete(mark);
      change(current.folding);
      foldVersion++;
    }
  }

  function toggleFold(id: string) {
    if (shutting.has(id)) {
      void glide((f) => f.collapsed.add(id), [id], true, true);
      return;
    }
    void glide(
      (f) => {
        if (f.collapsed.has(id)) f.collapsed.delete(id);
        else f.collapsed.add(id);
      },
      [id],
      false,
      true,
    );
  }

  function foldAll(open: boolean) {
    const sections = view?.sections.map((s) => s.id) ?? [];
    void glide(
      (f) => {
        f.collapsed.clear();
        if (!open) for (const id of sections) f.collapsed.add(id);
      },
      open ? [] : sections,
      false,
      true,
    );
  }

  /** A click on a title row outside its buttons folds it too: the whole row is the switch. */
  function fromRow(event: MouseEvent, id: string) {
    if ((event.target as HTMLElement).closest("button")) return;
    toggleFold(id);
  }

  /** „+“ of the declarations: the editable ontologies that do not declare the entity yet. */
  function declareMenu(event: MouseEvent) {
    if (!view || target.type !== "entity") return;
    const iri = target.iri;
    const declaring = new Set<number>();
    for (const section of view.sections)
      for (const group of section.groups)
        if (group.id === "declarations") for (const entry of group.entries) if (entry.type === "row") declaring.add(entry.row.provenance.doc);
    // Every ontology of the project, the ones that cannot take it greyed out with the reason.
    const entries: MenuEntry[] = ws.infos().map((info): MenuEntry => {
      const editable = ws.documents.get(info.id)?.editable ?? info.origin.type === "Project";
      const has = declaring.has(info.id);
      return {
        kind: "item",
        label: ws.ontologyName(info.id),
        checked: has ? "✓" : "",
        disabled: has || !editable,
        title: has ? "Declares It Already" : editable ? undefined : "Read-Only",
        run: () => void call(commands.declareEntity(iri, info.id, view?.revision ?? ws.revision)).catch((err) => ws.report(err)),
      };
    });
    menu = { entries, ...menuAt({ x: event.clientX, y: event.clientY }, event.currentTarget as HTMLElement), label: "Declare in Ontology" };
  }

  function addTo(id: string) {
    editing.key = null;
    current.folding.adding.add(id);
    current.folding.collapsed.delete(id);
    foldVersion++;
  }

  /** The item of the problem, if it is in the list. */
  function itemOf(problem: { anchor: import("../api/bindings").Anchor }, keys: Map<string, number>): number | null {
    if (!view) return null;
    const place = locateInView(view, problem.anchor);
    return place === null ? null : (keys.get(place.key) ?? null);
  }

  /** The marks along the scroll bar, from the height index after the list has settled. */
  let stripe = $state.raw<import("../scroll/overlay").RailMark[]>([]);
  $effect(() => {
    void items;
    const counted = problems.counted;
    void listHeight;
    void tick().then(() => {
      if (!list || !view) return;
      const keys = new Map(items.map((it, i) => [it.key, i] as const));
      const sections = new Map<string, number>();
      // A part folded away shows at its header's place.
      const header = (place: ReturnType<typeof locateInView>): number | null => {
        if (place === null) return null;
        const own = keys.get(place.key);
        if (own !== undefined) return own;
        const folded = [place.group, place.section].find((id) => id !== null && (keys.get(`g:${id}`) ?? keys.get(`s:${id}`)) !== undefined);
        if (folded === undefined || folded === null) return null;
        return keys.get(`g:${folded}`) ?? keys.get(`s:${folded}`) ?? sections.get(folded) ?? null;
      };
      stripe = stripeMarks(
        counted,
        (p) => header(locateInView(view!, p.anchor)),
        (i) => list!.offset(i),
        list.totalHeight(),
        Math.max(1, listHeight),
      );
    });
  });

  /** The item keys of the place of `anchor`, with the folds that hide it opened. */
  async function reveal(anchor: import("../api/bindings").Anchor): Promise<number> {
    if (!view) return -1;
    const place = locateInView(view, anchor);
    if (place === null) return -1;
    let opened = false;
    for (const id of [place.section, place.group]) if (id !== null && current.folding.collapsed.delete(id)) opened = true;
    if (opened) {
      touch(current.folding);
      foldVersion++;
      await tick();
    }
    const index = items.findIndex((it) => it.key === place.key);
    // The axiom filter hides the row: the filter goes, a place asked for is never swallowed.
    if (index < 0 && shownView !== view && filters(ws.axiomsScope(current.id))) {
      ws.setTabScope(current.id, everything());
      await tick();
      return items.findIndex((it) => it.key === place.key);
    }
    return index;
  }

  /** Scrolls the row a third from the top, focuses it and pins the popup of its problems. */
  async function showProblem(problem: import("../api/bindings").ViewProblem, position: { n: number; of: number } | null) {
    const index = await reveal(problem.anchor);
    if (index < 0 || !list) return;
    await focusAt(index);
    const element = list.element();
    if (element) list.scrollTo(Math.max(0, list.offset(index) - element.clientHeight / 3));
    await tick();
    const cell = list.element()?.querySelector<HTMLElement>(`[data-focus="${CSS.escape(items[index].key)}"]`);
    const marked = [...(cell?.querySelectorAll<HTMLElement>("[data-problems]") ?? [])];
    const at = marked.find((m) => m.dataset.problems?.split(" ").includes(problem.id)) ?? marked[0];
    if (at) popups.pin(at, null, position);
  }

  // The places of a rejected command are marked until the model changes or Esc.
  $effect(() => {
    const rejected = ws.rejected;
    problems.setTransient(
      rejected.flatMap((d) =>
        d.locations.flatMap((l) => (l.anchor ? [{ id: d.id, rule: d.rule, severity: "Error" as const, anchor: l.anchor, counted: false }] : [])),
      ),
    );
  });

  // A place asked for from elsewhere (a Navigate fix, the Problems window): shown once this tab has its view.
  $effect(() => {
    const wanted = ws.pendingReveal;
    void view;
    if (!wanted || !view || shown !== current.key) return;
    const mine =
      wanted.view.type === "Entity" ? target.type === "entity" && target.iri === wanted.view.iri : target.type === "ontology" && target.doc === wanted.view.doc;
    if (!mine) return;
    untrack(() => {
      ws.pendingReveal = null;
      if (wanted.anchor) void showProblem({ id: wanted.ids[0] ?? "", rule: "", severity: "Error", anchor: wanted.anchor, counted: true }, null);
    });
  });

  /** F2 / Shift+F2: the next or previous counted problem, wrapping. */
  async function step(forward: boolean) {
    const all = problems.all;
    const counted = problems.counted;
    if (counted.length === 0) return;
    const keys = new Map(items.map((it, i) => [it.key, i] as const));
    const at = items.findIndex((it) => it.key === current.focus);
    // `from`: an index into `all`; the row in focus decides, else the top of the view.
    let from: number | null = null;
    if (at >= 0) {
      const positions = all.map((p, i) => ({ i, item: itemOf(p, keys) })).filter((x) => x.item !== null && all[x.i].counted);
      const same = positions.filter((x) => x.item === at);
      if (same.length > 0) from = forward ? same[same.length - 1].i : same[0].i;
      else {
        const before = positions.filter((x) => (x.item as number) < at);
        const after = positions.filter((x) => (x.item as number) > at);
        from = forward ? (before.at(-1)?.i ?? null) : (after[0]?.i ?? null);
        if (!forward && from === null && before.length > 0) from = null;
      }
    }
    const next = nextProblem(all, from, forward);
    if (!next) return;
    const n = counted.indexOf(next) + 1;
    await showProblem(next, { n, of: counted.length });
  }

  async function jumpTo(id: string) {
    const problem = problems.counted.find((p) => p.id === id);
    if (problem) await showProblem(problem, null);
  }

  async function jumpToKey(key: string) {
    const problem = problems.counted.find((p) => problemKey(p.anchor) === key);
    if (problem) await showProblem(problem, null);
  }

  /** Alt+Enter: the popup of all problems of the row in focus, pinned; without one a note. */
  function problemsHere(first: boolean) {
    const cell = list?.element()?.querySelector<HTMLElement>(`[data-focus="${CSS.escape(current.focus ?? "")}"]`);
    const marked = [...(cell?.querySelectorAll<HTMLElement>("[data-problems]") ?? [])];
    const ids = [...new Set(marked.flatMap((m) => m.dataset.problems?.split(" ") ?? []))];
    if (ids.length === 0) {
      ws.notify({ kind: "info", text: "No Problems Here" });
      return;
    }
    if (!first) {
      popups.pin(marked[0], ids, null);
      return;
    }
    // Alt+Shift+Enter: the first fix of the first problem.
    void call(commands.diagnosticsById([ids[0]])).then((found) => {
      if (found[0]) void runFix(ws, found[0], 0);
    });
  }

  async function focusAt(index: number) {
    const item = items[index];
    if (!item) return;
    current.focus = item.key;
    list?.scrollToIndex(index);
    await tick();
    const node = list?.element()?.querySelector<HTMLElement>(`[data-focus="${CSS.escape(item.key)}"]`);
    node?.focus();
  }

  /** Whether `item` can be selected: a row of an axiom. */
  function selectable(item: Item | undefined): item is Extract<Item, { type: "entry" }> & { entry: { type: "row" } } {
    return item?.type === "entry" && item.entry.type === "row" && !pending(item.entry.row);
  }

  function prefixSelectable(item: Item | undefined): item is Extract<Item, { type: "entry" }> & { entry: { type: "prefix" } } {
    return item?.type === "entry" && item.entry.type === "prefix";
  }
  function selectionKeysFor(item: Item | undefined): string[] {
    return items.filter(prefixSelectable(item) ? prefixSelectable : selectable).map((it) => it.key);
  }

  /** The keys of the selectable rows in the order of the list. */
  const selectableKeys = $derived(items.filter((it) => selectable(it) || prefixSelectable(it)).map((it) => it.key));

  // Rows folded away, filtered or deleted leave the selection; another target starts without one.
  $effect(() => {
    const keys = selectableKeys;
    untrack(() => selection.retain(keys));
  });

  /** The rows of the selection, in the order of the list. */
  function selectedRows(): import("../api/bindings").Row[] {
    const keys = new Set(selection.keys);
    return items.flatMap((it) => (selectable(it) && keys.has(it.key) ? [it.entry.row] : []));
  }

  /** A press with Ctrl/Cmd or Shift on a row selects; Ctrl/Cmd on a reference opens it as before. */
  function onpress(event: MouseEvent, item: Item) {
    // The pill of a row acts on the selection it is part of.
    if ((!selectable(item) && !prefixSelectable(item)) || (event.target as Element).closest("button.ont")) return;
    const ctrl = event.ctrlKey || event.metaKey;
    if (!ctrl && !event.shiftKey) {
      if (!selection.has(item.key) || selection.many) selection.only(item.key);
      return;
    }
    const target = event.target as Element;
    if (ctrl && !event.shiftKey && target.closest("[data-ref],[data-doc],a")) return;
    event.preventDefault();
    event.stopPropagation();
    if (!selectionKeysFor(item).includes(selection.focus ?? "")) selection.clear();
    selection.press(item.key, { ctrl, shift: event.shiftKey }, selectionKeysFor(item));
    current.focus = item.key;
    (event.currentTarget as HTMLElement).focus();
  }

  /** The rows of editable axioms „Move Axioms“ takes: the selection, else the focused row. */
  function movableIds(): AxiomIdDto[] {
    const chosen = selection.size > 0 ? selectedRows() : [];
    const focused = items.find((it) => it.key === current.focus);
    const rowsToMove = chosen.length > 0 ? chosen : selectable(focused) ? [focused.entry.row] : [];
    return rowsToMove.filter((row) => row.provenance.editable).map((row) => row.id);
  }

  /** The ids a move of `row` takes: the editable rows of the selection if `row` is one of several, else `row`. */
  function moveIdsOf(row: import("../api/bindings").Row): AxiomIdDto[] {
    const key = items.find((it) => selectable(it) && it.entry.row === row)?.key;
    if (key !== undefined && selection.many && selection.has(key)) return selectedRows().filter((r) => r.provenance.editable).map((r) => r.id);
    return [row.id];
  }

  onMount(() => {
    const id = current.id;
    ws.movable.set(id, movableIds);
    return () => {
      if (ws.movable.get(id) === movableIds) ws.movable.delete(id);
    };
  });

  /** Move targets and previews for the open pill popup. Targets requiring imports open Move Axioms. */
  let pill: { heading: string; targets: PickItem[]; previews: Map<number, import("../api/bindings").MovePreview | null>; extra: import("../shell/menu").MenuEntry[]; anchor: HTMLElement; ids: AxiomIdDto[] } | null =
    $state(null);

  function openPillMenu(row: import("../api/bindings").Row, element: HTMLElement) {
    const ids = moveIdsOf(row);
    const sources = new Set(ids.map((id) => id.doc));
    const infos = ws
      .infos()
      .filter((info) => (ws.documents.get(info.id)?.editable ?? info.origin.type === "Project") && !(sources.size === 1 && sources.has(info.id)));
    const name = (doc: number) => ws.documents.get(doc)?.name ?? ws.fileName(doc);
    const count = ids.length > 1 ? `${ids.length} Rows ` : "";
    const doc = row.provenance.doc;
    const opened = {
      heading: `Move ${count}to`,
      targets: infos.map((info) => ({ id: info.id, name: name(info.id), tag: ws.tagClass(info.id), pending: true }) as PickItem),
      previews: new Map(),
      extra: menuEntries({ type: "pill", doc, current: ws.current === doc }, runMenu),
      anchor: element,
      ids,
    };
    pill = opened;
    const shown = pill;
    // The previews come one by one; the list shows at once.
    infos.forEach((info, i) => {
      void call(commands.previewMove(ids, info.id))
        .catch(() => null)
        .then((preview) => {
          if (pill !== shown) return;
          const item = shown.targets[i];
          shown.previews.set(info.id, preview);
          item.pending = false;
          const blocker = preview?.checks.find((c) => c.blocker)?.message;
          if (preview === null) item.blocked = "Cannot Be Planned";
          else if (blocker !== undefined) item.blocked = blocker;
          else if (preview.imports.length > 0) item.sign = `Needs an Import (${preview.imports.map((p) => p.name).join(", ")}): Opens Move Axioms`;
        });
    });
  }

  function pickPill(target: PickItem) {
    const ids = pill?.ids ?? [];
    if (ids.length === 0) return;
    const preview = pill?.previews.get(target.id);
    if (preview === undefined || preview === null || preview.imports.length > 0) ws.requestMove(ids, target.id);
    else void call(commands.moveAxioms(ids, target.id, false, view?.revision ?? ws.revision)).catch((err) => ws.report(err));
  }

  /** Deletes the selected rows as one step. */
  function deleteSelected() {
    const prefixes = items.filter(prefixSelectable).filter((it) => selection.has(it.key));
    if (prefixes.length && prefixes.every((it) => !it.entry.prefix.built_in) && target.type === "ontology" && (ws.documents.get(target.doc)?.editable ?? false)) {
      void actions.run(`Delete ${prefixes.length} Prefixes`, prefixes.map((it) => ({ type: "RemovePrefix" as const, doc: target.doc, prefix: it.entry.prefix.name })));
      selection.clear();
      return;
    }
    const list = selectedRows().filter((row) => row.provenance.editable);
    if (list.length === 0) return;
    void actions.run(
      list.length === 1 ? `Delete ${list[0].tokens.map((t) => t.text).join("")}` : `Delete ${list.length} Rows`,
      list.map((row) => ({ type: "RemoveComponent" as const, id: row.id })),
    );
    selection.clear();
  }

  /** What the context menu offers for the selection. */
  function selectionTarget(): MenuTarget {
    const prefixes = items.filter(prefixSelectable).filter((it) => selection.has(it.key));
    if (prefixes.length) return {
      type: "prefixSelection", count: prefixes.length,
      editable: target.type === "ontology" && (ws.documents.get(target.doc)?.editable ?? false) && prefixes.every((it) => !it.entry.prefix.built_in),
      text: prefixes.map((it) => `${it.entry.prefix.name}: ${it.entry.prefix.namespace}`).join("\n"),
    };
    const list = selectedRows();
    const editable = list.filter((row) => row.provenance.editable).length;
    const selected = items.filter((it) => selectable(it) && selection.has(it.key));
    const noun = selected.every((it) => it.type === "entry" && it.group.id === "gca") ? "GCAs" :
      list.every((row) => row.annotation !== null) ? "Annotations" : "Axioms";
    return {
      type: "selection",
      keys: [...selection.keys],
      count: list.length,
      editable,
      noun,
      text: list.map((row) => row.tokens.map((t) => t.text).join("")).join("\n"),
    };
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.key === "Escape" && ws.rejected.length > 0) ws.rejected = [];
    if (editing.key !== null) return;
    if ((event.key === "F10" && event.shiftKey) || event.key === "ContextMenu") {
      event.preventDefault();
      const active = document.activeElement;
      keyboardMenu = performance.now();
      openMenu(active instanceof HTMLElement && list?.element()?.contains(active) ? active : null, null);
      return;
    }
    const index = items.findIndex((it) => it.key === current.focus);
    if ((event.key === "ArrowDown" || event.key === "ArrowUp") && event.shiftKey && !event.altKey) {
      // Shift+↑/↓ widens the selection over the rows of axioms.
      event.preventDefault();
      if (selection.focus !== current.focus && (selectable(items[index]) || prefixSelectable(items[index]))) selection.only(items[index].key);
      const next = selection.extend(event.key === "ArrowDown" ? 1 : -1, selectionKeysFor(items[index]));
      const at = items.findIndex((it) => it.key === next);
      if (at >= 0) void focusAt(at);
      return;
    }
    if (shortcutLetter(event) === "a" && (event.ctrlKey || event.metaKey) && !event.shiftKey && !event.altKey) {
      if ((event.target as Element).closest("input, textarea, [contenteditable]")) return;
      event.preventDefault();
      selection.all(selectionKeysFor(items[index]));
      return;
    }
    if (event.key === "Escape" && selection.many) {
      event.preventDefault();
      selection.collapse();
      return;
    }
    if ((event.key === "ArrowDown" || event.key === "ArrowUp") && event.altKey) {
      event.preventDefault();
      if (index >= 0) moveRow(items[index].key, event.key === "ArrowDown" ? 1 : -1);
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const step = event.key === "ArrowDown" ? 1 : -1;
      for (let i = index + step; i >= 0 && i < items.length; i += step) {
        if (focusable(items[i])) {
          void focusAt(i);
          if (selectable(items[i]) || prefixSelectable(items[i])) selection.only(items[i].key);
          else selection.clear();
          break;
        }
      }
    } else if (event.key === "Enter" && event.altKey && index >= 0) {
      // The problems of the row: Alt+Enter shows them with their fixes, Alt+Shift+Enter applies the first fix.
      event.preventDefault();
      problemsHere(event.shiftKey);
    } else if (event.key === "Enter" && index >= 0) {
      const item = items[index];
      if (item.type === "section" && item.foldable) toggleFold(item.id);
      else if (item.type === "group" && item.foldable) toggleFold(item.group.id);
      else rows.get(item.key)?.act("edit");
      event.preventDefault();
    } else if (event.key === "Delete" && selection.many) {
      deleteSelected();
      event.preventDefault();
    } else if (event.key === "Delete" && index >= 0) {
      rows.get(items[index].key)?.act("delete");
      event.preventDefault();
    }
  }

  /** Whether the row of `item` moves in the text: only rows of the ordered groups of an editable ontology. */
  function orderFor(item: Item): Order | null {
    if (item.type !== "entry" || !view || target.type !== "ontology") return null;
    const editable = ws.documents.get(target.doc)?.editable ?? false;
    return orderOf(item.group, item.group.entries.indexOf(item.entry), view.format ?? "", editable);
  }

  /** Sends a move of the text; the view follows with the event. */
  function sendMove(move: { item: TextItemDto; before: TextItemDto | null } | null) {
    if (!move || !view || target.type !== "ontology") return;
    void call(commands.moveInText(target.doc, move.item, move.before, view.revision)).catch((err) => ws.report(err));
  }

  /** Moves the row of `key` one step (Move Up / Move Down, Alt+↑ / Alt+↓). */
  function moveRow(key: string, step: -1 | 1) {
    const item = items.find((it) => it.key === key);
    if (item?.type !== "entry") return;
    const order = orderFor(item);
    if (!order || !(step === -1 ? order.up : order.down)) {
      if (order?.reason) ws.notify({ kind: "info", text: order.reason });
      return;
    }
    sendMove(moveStep(item.group, item.group.entries.indexOf(item.entry), step));
  }

  /** Whether the row of `item` shows a grip to drag it. */
  function grip(item: Item): "drag" | "why" | null {
    if (item.type !== "entry" || !ORDERED_GROUPS.has(item.group.id)) return null;
    const order = orderFor(item);
    if (!order || !textItem(item.entry)) return null;
    return order.reason === null ? (order.up || order.down ? "drag" : null) : "why";
  }

  /** Drags the row of `item` within its group: a line shows the gap; dropped, the move goes to the core. */
  function dragRow(event: PointerEvent, item: Item) {
    if (item.type !== "entry") return;
    const reason = orderFor(item)?.reason;
    if (reason) {
      let reported = false;
      startDrag(event, { title: "", icon: icons.grip }, () => {
        if (!reported) {
          ws.notify({ kind: "info", text: reason });
          reported = true;
        }
        return null;
      }, () => {});
      return;
    }
    const group = item.group;
    const index = group.entries.indexOf(item.entry);
    const root = list?.element();
    if (!root) return;
    // The rows of the group in sight, with their place among the rows that move.
    const movableKeys = items
      .filter((it): it is Extract<Item, { type: "entry" }> => it.type === "entry" && it.group.id === group.id && textItem(it.entry) !== null)
      .map((it) => it.key);
    const title = (event.currentTarget as HTMLElement).closest(".cell")?.textContent?.trim().slice(0, 60) ?? "";
    startDrag(
      event,
      { title, icon: icons.grip },
      (point) => {
        const visible: { at: number; top: number; bottom: number; left: number; width: number }[] = [];
        movableKeys.forEach((key, at) => {
          const node = root.querySelector<HTMLElement>(`.cell[data-key="${CSS.escape(key)}"]`);
          if (!node) return;
          const r = node.getBoundingClientRect();
          visible.push({ at, top: r.top, bottom: r.bottom, left: r.left, width: r.width });
        });
        if (visible.length === 0) return null;
        const first = visible[0];
        const last = visible[visible.length - 1];
        if (point.x < first.left || point.x > first.left + first.width || point.y < first.top - 24 || point.y > last.bottom + 24) return null;
        const j = gapAt(visible, point.y);
        const gap = j < visible.length ? visible[j].at : last.at + 1;
        const y = j < visible.length ? visible[j].top : last.bottom;
        return { value: gap, label: "Move Here", preview: { x: first.left + 8, y: y - 1, w: first.width - 16, h: 2 } };
      },
      (to) => sendMove(moveTo(group, index, to.value)),
    );
  }

  // At once, not after the event: the keys read the focused row right after. A focus that comes in is no removal in
  // the middle of an update.
  function onfocusin(event: FocusEvent) {
    const node = (event.target as HTMLElement).closest<HTMLElement>("[data-focus]");
    if (node?.dataset.focus) current.focus = node.dataset.focus;
  }

  function register(node: HTMLElement, key: string) {
    void node;
    return {
      destroy() {
        rows.delete(key);
      },
    };
  }

  /** The tables of the list by their items: from the header row to the last item of the group. */
  const tableRanges = $derived.by(() => {
    const out: { id: string; start: number; end: number }[] = [];
    for (let i = 0; i < items.length; i++) {
      const it = items[i];
      if (it.type !== "thead") continue;
      let end = i + 1;
      while (end < items.length && "group" in items[end] && (items[end] as { group: { id: string } }).group.id === it.group.id) end++;
      out.push({ id: it.group.id, start: i, end });
      i = end - 1;
    }
    return out;
  });

  /** In „Scroll Whole View“ the list is as wide as its widest table. */
  const listWidth = $derived(ws.wideTables === "Whole" ? widest(tableRanges.map((r) => r.id), ws.columns) : 0);

  /** The sideways bars of the tables in „Scroll Each Table“, in the content of the list: each spans its table and its
   *  rail sticks to the bottom of what shows of it. */
  const bars = $derived.by((): TableBar[] => {
    void tables.width;
    if (ws.wideTables !== "Scroll" || !list || tableRanges.length === 0) return [];
    const spans: TableSpan[] = tableRanges.map((r) => ({ id: r.id, top: list!.offset(r.start) - reserve, bottom: list!.offset(r.end) - reserve }));
    return tableBars(spans, tables);
  });

  /** Room below the content: about seven rows, at most half the view. */
  const tail = $derived(Math.min(7 * 27, Math.round(listHeight / 2)));

  /** The group (or bare section) under the pointer: its „+“ shows while the pointer is on its title or its rows. */
  let hovered: string | null = $state(null);
  function owner(it: Item): string | null {
    if (it.type === "section") {
      const groups = view?.sections.find((s) => s.id === it.id)?.groups;
      if (it.id === "imports" && ws.compactEmpty && groups?.every((group) => group.entries.length === 0)) return groups[0]?.id ?? null;
      return groups && groups.length === 1 && groups[0].bare ? groups[0].id : null;
    }
    return "group" in it ? it.group.id : null;
  }
  function onpointerover(event: PointerEvent) {
    const cell = (event.target as Element).closest<HTMLElement>("[data-owner]");
    const next = cell?.dataset.owner ?? null;
    if (next !== hovered) hovered = next;
  }

  // Context menus.
  let menu: OpenMenu | null = $state(null);
  /** When the keyboard opened a menu: the `contextmenu` the key also sends is not a second one. */
  let keyboardMenu = 0;
  const popups = popupContext();

  function oncontextmenu(event: MouseEvent) {
    event.preventDefault();
    if (performance.now() - keyboardMenu < 300) return;
    // A field being edited keeps the pointer for its text.
    if (editing.key !== null && (event.target as Element).closest("input, textarea, [contenteditable]")) return;
    openMenu(event.target as Element, { x: event.clientX, y: event.clientY });
  }

  function openMenu(element: Element | null, point: { x: number; y: number } | null) {
    const targets = element ? menuTargets(element) : [];
    const parts = (targets.length > 0 ? targets : [emptyTarget()]).map((t) => menuEntries(t, runMenu));
    const entries = parts.flatMap((part, i) => (i === 0 ? part : [{ kind: "separator" as const }, ...part]));
    menu = { entries, ...menuAt(point, element), label: "Context Menu" };
  }

  function emptyTarget(): MenuTarget {
    return { type: "empty", wide: ws.wideTables };
  }

  /** What `element` is part of, most specific first: a file path, a reference or an ontology pill, then its row. */
  function menuTargets(element: Element): MenuTarget[] {
    const cell = element.closest<HTMLElement>(".cell[data-key]");
    const item = cell ? items.find((it) => it.key === cell.dataset.key) : undefined;
    if (!item) return [];
    const out: MenuTarget[] = [];
    const part = element.closest<HTMLElement>("[data-menu]");
    const path = part?.dataset.path;
    if (part?.dataset.menu === "catalog" && path) out.push({ type: "catalog", path });
    if (part?.dataset.menu === "path" && path) {
      const relative = shownPath(path);
      const inside = relative !== path;
      out.push({ type: "path", path, relative: inside ? relative : null, doc: target.type === "ontology" ? target.doc : null });
    }
    // Rows of imports and prefixes have their own menu for their IRIs.
    const plain = item.type === "nested" || (item.type === "entry" && item.entry.type === "row");
    const pill = plain ? element.closest<HTMLElement>(".ont[data-doc]") : null;
    const reference = plain && !pill ? element.closest<HTMLElement>("[data-ref],[data-doc]") : null;
    if (pill) {
      const doc = Number(pill.dataset.doc);
      out.push({ type: "pill", doc, current: ws.current === doc });
    } else if (reference) {
      const ref = referenceOf(reference);
      if (ref) out.push(ref);
    }
    // A row of a selection of several: the menu acts on all of them; another row is selected alone.
    if ((selectable(item) || prefixSelectable(item)) && selection.many && selection.has(item.key)) {
      out.push(selectionTarget());
      return out;
    }
    if ((selectable(item) || prefixSelectable(item)) && !selection.has(item.key)) selection.only(item.key);
    const own = itemTarget(item, element);
    if (own) out.push(own);
    return out;
  }

  function referenceOf(element: HTMLElement): MenuTarget | null {
    if (element.dataset.ref) {
      const iri = element.dataset.ref;
      const kind = (element.dataset.kind as EntityKindDto | undefined) ?? null;
      return { type: "reference", target: { type: "entity", iri }, iri, name: element.textContent?.trim() || iri, kind };
    }
    const doc = Number(element.dataset.doc);
    if (!Number.isFinite(doc)) return null;
    return { type: "reference", target: { type: "doc", doc }, iri: null, name: ws.documents.get(doc)?.name ?? element.textContent?.trim() ?? "" };
  }

  function itemTarget(item: Item, element: Element): MenuTarget | null {
    const editable = target.type === "ontology" && (ws.documents.get(target.doc)?.editable ?? false);
    switch (item.type) {
      case "section": {
        const groups = view?.sections.find((s) => s.id === item.id)?.groups;
        const bare = groups && groups.length === 1 && groups[0].bare ? groups[0] : item.id === "imports" && ws.compactEmpty && groups?.every((group) => group.entries.length === 0) ? groups[0] : null;
        return { type: "title", id: item.id, addId: bare?.id, open: item.open, foldable: item.foldable, add: bare && bare.add !== null && bare.add !== "Characteristic" ? item.title : null };
      }
      case "group":
        return { type: "title", id: item.group.id, open: item.open, foldable: item.foldable, add: item.group.add !== null ? item.group.title : null };
      case "head":
        return view
          ? {
              type: "iri",
              key: item.key,
              which: "IRI",
              value: view.head.iri,
              editable: false,
              pinned: ws.pinIri,
              entity: view.head.kind !== "Ontology" ? { kind: view.head.kind, name: view.head.title } : null,
            }
          : null;
      case "nested": {
        const info = rows.get(item.key)?.menuInfo?.();
        return info ? { type: "row", key: item.key, info, order: null } : null;
      }
      case "entry": {
        const entry = item.entry;
        if (entry.type === "row") {
          const info = rows.get(item.key)?.menuInfo?.();
          return info ? { type: "row", key: item.key, info, order: orderFor(item) } : null;
        }
        if (entry.type === "import") {
          const source = entry.imp.source;
          return {
            type: "import",
            key: item.key,
            iri: entry.imp.iri,
            doc: entry.imp.resolved,
            catalog: source.type === "Catalog" ? source.catalog : null,
            web: source.type === "Web",
            cached: entry.imp.info.cached_ms !== null,
            editable,
            order: orderFor(item),
          };
        }
        if (entry.type === "indirect") {
          return { type: "indirect", key: item.key, iri: entry.imp.iri, doc: entry.imp.resolved, importDoc: target.type === "ontology" ? target.doc : 0 };
        }
        if (entry.type === "prefix") {
          const prefix = entry.prefix;
          return { type: "prefix", key: item.key, name: prefix.name, namespace: prefix.namespace, editable, builtIn: prefix.built_in, order: orderFor(item) };
        }
        if (entry.type === "ids") {
          if (element.closest(".obox")) return null;
          const lines = [...(element.closest(".iris")?.querySelectorAll(".iri") ?? [])];
          const line = element.closest(".iri");
          return line !== null && lines.indexOf(line) === 1
            ? { type: "iri", key: item.key, which: "Version IRI", value: entry.versionIri, editable, pinned: null }
            : { type: "iri", key: item.key, which: "Ontology IRI", value: entry.ontologyIri, editable, pinned: ws.pinIri };
        }
        return null;
      }
      default:
        return null;
    }
  }

  async function copyText(text: string) {
    try {
      await navigator.clipboard.writeText(text);
    } catch (err) {
      ws.report(err);
    }
  }

  function tabTarget(ref: HoverTarget): TabTarget | null {
    if (ref.type === "doc") return { type: "ontology", doc: ref.doc };
    if (ref.type === "entity") return { type: "entity", iri: ref.iri };
    return null;
  }

  function runMenu(action: MenuAction) {
    switch (action.type) {
      case "edit":
        rows.get(action.key)?.act(action.part === "name" ? "name" : action.part === "version" ? "version" : "edit");
        break;
      case "deleteRows":
        deleteSelected();
        break;
      case "newBelow":
        ws.requestNewEntity({ type: "below", kind: action.kind, parent: action.iri, name: action.name });
        break;
      case "copyRows": {
        const ids = selectedRows()
          .filter((row) => !row.provenance.editable)
          .map((row) => row.id);
        if (ids.length > 0) void call(commands.copyToCurrent(ids, view?.revision ?? ws.revision)).catch((err) => ws.report(err));
        break;
      }
      case "moveRows": {
        const ids = action.keys.flatMap((key) => {
          const it = items.find((i) => i.key === key);
          return selectable(it) && it.entry.row.provenance.editable ? [it.entry.row.id] : [];
        });
        if (ids.length > 0) ws.requestMove(ids);
        break;
      }
      case "annotate":
      case "valueType":
      case "copyTo":
      case "delete":
      case "refresh":
        rows.get(action.key)?.act(action.type);
        break;
      case "move":
        moveRow(action.key, action.step);
        break;
      case "copy":
        void copyText(action.text);
        break;
      case "copyIri": {
        const ref = action.target;
        if (ref.type === "entity") void copyText(ref.iri);
        else if (ref.type === "doc")
          void call(commands.viewDocument(ref.doc))
            .then((doc) => (doc.ontology_iri === null ? ws.notify({ kind: "info", text: "No Ontology IRI" }) : copyText(doc.ontology_iri)))
            .catch((err) => ws.report(err));
        break;
      }
      case "open":
        openTarget(ws, action.target);
        break;
      case "openRight": {
        const to = tabTarget(action.target);
        if (to) ws.openToTheRight(to);
        break;
      }
      case "openFile":
        openFile(ws, action.path);
        break;
      case "browser":
        void followLink(ws, action.href);
        break;
      case "importPaths": {
        const node = list?.element()?.querySelector<HTMLElement>(`.cell[data-key="${CSS.escape(action.key)}"] .via`);
        const it = items.find((i) => i.key === action.key);
        if (node && it?.type === "entry" && it.entry.type === "indirect" && target.type === "ontology") {
          popups.showAt(node, { type: "import", doc: target.doc, iri: it.entry.imp.iri });
        }
        break;
      }
      case "pin":
        ws.pinIri = action.on;
        break;
      case "focusProject":
        if (action.doc !== null) ws.shell?.selectInProject(action.doc);
        else ws.shell?.selectFileInProject(action.path);
        break;
      case "reveal":
        void call(commands.revealInExplorer(action.path)).catch((err) => ws.report(err));
        break;
      case "add":
        addTo(action.id);
        break;
      case "fold":
        toggleFold(action.id);
        break;
      case "foldAll":
        foldAll(action.open);
        break;
      case "wide":
        ws.wideTables = action.mode;
        break;
      case "makeCurrent":
        void ws.setCurrent(action.doc);
        break;
    }
  }

  /** The widths of the annotation columns of `group` as CSS variables. */
  function columnStyle(group: VGroup): string | undefined {
    const vars = annotationColumns(ws.columns, typeColumn(group));
    const text = Object.entries(vars)
      .map(([name, value]) => `${name}: ${value}`)
      .join("; ");
    return text === "" ? undefined : text;
  }

  /** Lock and tag of an entity only read-only ontologies declare, for its IRI line. */
  function importedOf(head: Arranged["head"]) {
    const from = head.importedFrom;
    return from ? { doc: from.doc.id, name: from.doc.name, title: from.title, tag: ws.tagClass(from.doc.id) } : null;
  }

  /** Dragging the thumb of a table's bar scrolls the table. */
  function grabBar(event: PointerEvent, bar: TableBar) {
    if (event.button !== 0) return;
    event.preventDefault();
    const thumb = event.currentTarget as HTMLElement;
    thumb.classList.add("held");
    const start = event.clientX;
    const from = bar.from;
    const move = (e: PointerEvent) => tables.set(bar.id, offsetAt(bar.id, tables.width, bar, from + e.clientX - start, ws.columns));
    followPress(event, move, () => thumb.classList.remove("held"));
  }

  // The width and height of the list: how far the tables scroll, where their bars lie.
  $effect(() => {
    const element = list?.element();
    if (!element) return;
    const size = () => {
      tables.width = element.clientWidth;
      listHeight = element.clientHeight;
    };
    size();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(size);
    observer.observe(element);
    return () => observer.disconnect();
  });

  // A new target after the first: load it.
  let loaded: string | null = null;
  $effect(() => {
    const key = current.key;
    untrack(() => {
      if (loaded !== null && loaded !== key) retarget();
      loaded = key;
    });
  });

  onMount(() => {
    void load();
    const stop = ws.subscribe((event) => {
      void patch(event, performance.now());
    });
    const stopIndex = ws.onIndexReady(() => void renamed());
    const stopProblems = ws.onDiagnostics(() => problems.changed());
    ws.steppers.set(current.id, (forward) => void step(forward));
    ws.views.set(current.id, {
      list: () => list,
      items: () => items,
      view: () => view,
      foldAll,
    });
    return () => {
      stop();
      stopIndex();
      stopProblems();
      ws.steppers.delete(current.id);
      problems.dispose();
      ws.views.delete(current.id);
    };
  });

  $effect(() => {
    if (list && current.scrollTop > 0) list.scrollTo(current.scrollTop);
  });

  // Editing ended after a change on disk held the view back: it shows what is on disk now.
  $effect(() => {
    if (editing.key === null && editing.outside) {
      editing.outside = false;
      void load();
    }
  });
</script>

<div class="editor" role="presentation" {onkeydown} {onfocusin} {onpointerover} {oncontextmenu} onpointerleave={() => (hovered = null)}>
  {#if view && !error && !overdue && floating}
    {@const head = view.head}
    <div class="float" class:stuck transition:fade>
      {#if offBar}
        <!-- svelte-ignore a11y_no_static_element_interactions (the tab itself is the keyboard's way) -->
        <span class="who" ondblclick={() => ws.revealTab(current.id)}>
          <span class="kb kb-{head.kind}" title={head.kindLabel}>{badgeLetter(head.kind)}</span>
          <span
            class="ft"
            class:mono={head.kind !== "Ontology"}
            title={[head.iri, head.titleSource].filter(Boolean).join("\n")}>{head.title}</span
          >
        </span>
      {/if}
      {#if stuck}
        <!-- svelte-ignore a11y_no_static_element_interactions (the line in the list is the keyboard's way) -->
        <span class="fiw" ondblclick={(e) => !(e.target as HTMLElement).closest("button") && void toIri()}>
          <IriLine
            label={head.kind === "Ontology" ? "Ontology IRI" : "IRI"}
            value={head.iri}
            editable={false}
            entity={head.kind !== "Ontology"}
            imported={importedOf(head)}
            mark={head.kind !== "Ontology" ? problems.entity(head.iri ?? "") : null}
            flat
            pinned={ws.pinIri}
            onpin={(on) => (ws.pinIri = on)}
          />
        </span>
      {/if}
    </div>
  {/if}
  {#if view && !error && !overdue && target.type !== "file"}
    <div class="vtools"><ViewTools {ws} tab={current} {hidden} {problems} onjump={(id) => void jumpTo(id)} onstep={(forward) => void step(forward)} /></div>
  {/if}
  {#if progress !== undefined && !error && !overdue}
    <div class="progress" transition:fade><ProgressBar value={progress} label="Mapping Source Texts" track={false} /></div>
  {/if}
  {#if error}
    <p class="error" role="alert">{error}</p>
  {:else if !view || overdue}
    <!-- A new target waited `STALE_MS` with the old view already: the skeleton shows at once. -->
    <Skeleton shape={target.type === "ontology" ? "ontology" : "entity"} delay={overdue ? 0 : STALE_MS} />
  {:else}
    <VirtualList
      bind:this={list}
      {items}
      key={(it) => it.key}
      {estimate}
      onindexed={(ms) => {
        if (parts) parts.index += ms;
      }}
      label={view.head.title}
      role="tree"
      pad={reserve}
      width={listWidth}
      onscrolled={(top) => {
        current.scrollTop = top;
        restick();
      }}
      onrange={(start, end) => {
        inSight = { start, end };
        fillSoon();
      }}
      {tail}
      marks={stripe}
      onmark={(key) => void jumpToKey(key)}
    >
      {#snippet item(it, i)}
        <!-- svelte-ignore a11y_no_noninteractive_tabindex (rows are tree items with tabindex -1; others have none) -->
        <div
          class="cell"
          class:first={i === 0}
          class:before-sec={items[i + 1]?.type === "section" || items[i + 1]?.type === "group" || items[i + 1]?.type === "gap"}
          class:focused={current.focus === it.key}
          class:selected={selection.many && selection.has(it.key)}
          onclickcapture={(e) => onpress(e, it)}
          data-owner={owner(it) ?? undefined}
          data-key={it.key}
          title={grip(it) === "why" && it.type === "entry" && it.group.id !== "imports.direct" ? (orderFor(it)?.reason ?? undefined) : undefined}
          style={"group" in it ? columnStyle(it.group) : undefined}
          data-focus={focusable(it) ? it.key : undefined}
          tabindex={focusable(it) ? -1 : undefined}
          role={focusable(it) ? "treeitem" : "none"}
          aria-selected={focusable(it) ? current.focus === it.key || selection.has(it.key) : undefined}
        >
          {#if it.type === "head" && view}
            <div class="ind head">
              <IriLine
                label="IRI"
                value={view.head.iri}
                editable={false}
                entity
                imported={importedOf(view.head)}
                mark={problems.entity(view.head.iri ?? "")}
                pinned={ws.pinIri}
                onpin={(on) => (ws.pinIri = on)}
              />
            </div>
          {:else if it.type === "section"}
            {@const only = view?.sections.find((s) => s.id === it.id)?.groups}
            {@const bare = only && only.length === 1 && only[0].bare ? only[0] : it.id === "imports" && ws.compactEmpty && only?.every((group) => group.entries.length === 0) ? only[0] : null}
            <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions (the title button is the keyboard's way) -->
            <div class="sec-h" class:open={it.open} class:static={!it.foldable} onclick={(e) => { if (it.foldable) fromRow(e, it.id); }}>
              <button type="button" class="sec-t" aria-expanded={it.foldable ? it.open : undefined} onclick={() => { if (it.foldable) toggleFold(it.id); }}>
                <span class="car" class:ghost={!it.foldable} class:rot={it.open && !shutting.has(it.id)}>{@html icons.caretRight}</span><span class="tt">{it.title}</span>
                {#if it.count !== null}<span class="cnt">{it.count}</span>{/if}
              </button>
              {#if bare && bare.add !== null && bare.add !== "Characteristic"}
                <button type="button" class="ib sm add" class:show={(it.open || !it.foldable) && hovered === bare.id} title="Add {it.title}" aria-label="Add {it.title}" onclick={() => addTo(bare.id)}><Plus /></button>
              {:else if bare && bare.id === "declarations" && target.type === "entity"}
                <button type="button" class="ib sm add" class:show={(it.open || !it.foldable) && hovered === bare.id} title="Declare in Another Ontology" aria-label="Declare in Another Ontology" onclick={declareMenu}><Plus /></button>
              {/if}
            </div>
          {:else if it.type === "group"}
            <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions (the title button is the keyboard's way) -->
            <div class="grp-h" class:open={it.open} class:static={!it.foldable} onclick={(e) => { if (it.foldable) fromRow(e, it.group.id); }}>
              <button type="button" class="grp-t" aria-expanded={it.foldable ? it.open : undefined} onclick={() => { if (it.foldable) toggleFold(it.group.id); }}>
                <span class="car" class:ghost={!it.foldable} class:rot={it.open && !shutting.has(it.group.id)}>{@html icons.caretRight}</span><span class="tt">{it.group.title}</span>
                {#if it.count !== null}<span class="cnt">{it.count}</span>{/if}
              </button>
              {#if it.group.add !== null}
                <button type="button" class="ib sm add" class:show={(it.open || !it.foldable) && hovered === it.group.id} title="Add {it.group.title}" aria-label="Add {it.group.title}" onclick={() => addTo(it.group.id)}><Plus /></button>
              {:else if it.group.id === "declarations" && target.type === "entity"}
                <button type="button" class="ib sm add" class:show={(it.open || !it.foldable) && hovered === it.group.id} title="Declare in Another Ontology" aria-label="Declare in Another Ontology" onclick={declareMenu}><Plus /></button>
              {/if}
            </div>
          {:else if it.type === "annotationHead"}
            <div class="ann-head" role="row" aria-label="Annotation Columns">
              {#each [{ title: "Property", key: PROPERTY_COLUMN, min: COLUMN_MIN }, { title: "Type", key: TYPE_COLUMN, min: TYPE_MIN }] as column (column.key)}
                <span class="ann-th" role="columnheader">{column.title}<span class="cgrip" role="separator" aria-orientation="vertical" aria-label="Resize {column.title}" title="Drag to Resize · Double-Click to Reset"
                  onpointerdown={(e) => dragColumn(e, (e.currentTarget.parentElement as HTMLElement).offsetWidth, column.min, (w) => (ws.columns[column.key] = w))}
                  ondblclick={() => delete ws.columns[column.key]}></span></span>
              {/each}
              <span role="columnheader">Value</span>
            </div>
          {:else if it.type === "thead"}
            <TableRow table={it.group.id} head label="{it.group.title} Columns">
              {#each TABLES[it.group.id] ?? [] as column, c (c)}
                {@const key = columnKey(it.group.id, c)}
                <span class="td th-cell" class:num={column.num} role="columnheader"
                  >{column.title}{#if column.title !== ""}<!-- The border at its right: drag to resize, double click resets. --><span
                      class="cgrip"
                      role="separator"
                      aria-orientation="vertical"
                      aria-label="Resize {column.title}"
                      title="Drag to Resize · Double-Click to Reset"
                      onpointerdown={(e) => dragColumn(e, (e.currentTarget.parentElement as HTMLElement).offsetWidth, COLUMN_MIN, (w) => (ws.columns[key] = w))}
                      ondblclick={() => delete ws.columns[key]}
                    ></span>{/if}</span
                >
              {/each}
            </TableRow>
          {:else if it.type === "entry"}
            {#if grip(it) === "drag" || (grip(it) === "why" && it.group.id === "imports.direct")}
              <!-- Drag to reorder in the text. -->
              <span class="rgrip" role="presentation" title="Drag to Reorder · Alt+↑ / Alt+↓" onpointerdown={(e) => dragRow(e, it)}>{@html icons.grip}</span>
            {/if}
            {#if it.entry.type === "row" && pending(it.entry.row)}
              <!-- Its content is on the way. -->
              <div class="ind pend" aria-busy="true"><span class="bone" class:still={motion() === 0}></span></div>
            {:else if it.entry.type === "declarations"}
              <div class="ind" use:register={it.key}>
                <DeclarationPills rows={it.entry.rows} />
              </div>
            {:else if it.entry.type === "row" && it.group.id === "usages"}
              <div use:register={it.key}>
                <UsageRow
                  bind:this={
                    () => undefined,
                    (component) => {
                      if (component) rows.set(it.key, component);
                    }
                  }
                  row={it.entry.row}
                />
              </div>
            {:else if it.entry.type === "row"}
              <div class="ind" use:register={it.key}>
                <StatementRow
                  bind:this={
                    () => undefined,
                    (component) => {
                      if (component) rows.set(it.key, component);
                    }
                  }
                  mode="row"
                  row={it.entry.row}
                  group={it.group}
                />
              </div>
            {:else if it.entry.type === "characteristics"}
              <Characteristics groups={it.entry.groups} />
            {:else}
              <div class="ind" use:register={it.key}>
                <OntologyEntry
                  bind:this={
                    () => undefined,
                    (component) => {
                      if (component) rows.set(it.key, component);
                    }
                  }
                  entry={it.entry}
                />
              </div>
            {/if}
          {:else if it.type === "nested"}
            <div class="ind" use:register={it.key}>
              <StatementRow
                bind:this={
                  () => undefined,
                  (component) => {
                    if (component) rows.set(it.key, component);
                  }
                }
                mode="nested"
                row={it.row}
                annotation={it.annotation}
                depth={it.depth}
              />
            </div>
          {:else if it.type === "add"}
            <div class="ind">
              {#if it.group.add === "Prefix"}
                <OntologyEntry entry={null} adding />
              {:else}
                <StatementRow mode="add" group={it.group} />
              {/if}
            </div>
          {:else if it.type === "addNested"}
            <div class="ind"><StatementRow mode="addNested" row={it.row} path={it.path} depth={it.depth} /></div>
          {:else if it.type === "gap"}
            <div class="gap"></div>
          {:else if it.type === "empty"}
            <button type="button" class="none-add" onclick={() => addTo(it.group.id)}>
              <Plus /> Add {it.group.title}
            </button>
          {/if}
        </div>
      {/snippet}
      {#snippet overlay()}
        {#each bars as bar (bar.id)}
          <div class="tspan" style:top="{bar.top}px" style:height="{bar.height}px" aria-hidden="true">
            <!-- svelte-ignore a11y_no_static_element_interactions (Wrap to View Width is the keyboard's way to see all columns) -->
            <div class="ovs-rail ovs-x tbar" style:width="{bar.track}px" style:height="{RAIL}px">
              <div class="ovs-thumb" style:width="{bar.size}px" style:transform="translateX({bar.from}px)" onpointerdown={(e) => grabBar(e, bar)}></div>
            </div>
          </div>
        {/each}
      {/snippet}
    </VirtualList>
  {/if}
  {#if menu}<ContextMenu {menu} onclose={() => (menu = null)} />{/if}
  {#if pill}<PickPopup heading={pill.heading} targets={pill.targets} extra={pill.extra} anchor={pill.anchor} onpick={pickPill} onclose={() => (pill = null)} />{/if}
</div>

<style>
  /* The border at the right of a column of a table's header row: a line while the pointer is on
     it, in the middle of the gap. */
  .th-cell {
    position: relative;
  }
  .cgrip {
    position: absolute;
    top: -4px;
    bottom: -4px;
    right: calc(-3px - var(--gap, 10px) / 2);
    width: 6px;
    cursor: col-resize;
    z-index: 1;
    background: linear-gradient(var(--separator), var(--separator)) center / 1px 55% no-repeat;
  }
  .ann-head {
    display: grid;
    grid-template-columns: var(--prop-col, minmax(80px, min(200px, 45%))) var(--type-w, auto) minmax(0, 1fr);
    gap: 8px;
    padding: 4px calc(var(--scroll-guard) + 56px) 4px var(--indent);
    color: var(--text-faint);
    font-size: var(--size-badge);
  }
  .ann-th { position: relative; min-width: 0; }
  .cgrip:hover,
  .cgrip:global(.held) {
    background: linear-gradient(var(--accent), var(--accent)) center / 2px 100% no-repeat;
  }
  .editor {
    /* Where the text of title rows and rows starts: section, group and row alike. */
    --indent: 31px;
    position: relative;
    height: 100%;
    min-height: 0;
    background: var(--bg-editor);
  }
  /* The bar above the content: over the rows, beneath the scroll bar; the IRI line in it lies exactly where
     it lay in the list. */
  .float {
    position: absolute;
    z-index: 4;
    top: 0;
    left: 0;
    right: 0;
    display: flex;
    align-items: center;
    gap: 14px;
    height: 30px;
    /* Clear of Expand All / Collapse All at its right. */
    padding: 0 calc(var(--float-right, var(--scroll-guard)) + 56px) 0 12px;
    background: var(--bg-editor);
    border-bottom: 1px solid var(--border);
    box-shadow: var(--shadow-menu);
  }
  .float.stuck:not(:has(.who)) {
    padding-left: var(--indent);
  }
  .who {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    min-width: 0;
    flex: none;
    max-width: 40%;
    cursor: default;
  }
  .fiw {
    min-width: 0;
    flex: 1;
  }
  /* The toolbar at the top right: over the right end of the top row, in the bar while there is one. */
  .vtools {
    position: absolute;
    z-index: 5;
    top: 2px;
    right: var(--float-right, var(--scroll-guard));
  }
  /* The progress of a partial view: at the very top, beneath the line of the tab bar, above the bar. */
  .progress {
    position: absolute;
    z-index: 6;
    top: 0;
    left: 0;
    right: 0;
    height: 2px;
    overflow: hidden;
    pointer-events: none;
  }
  .ft {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--size-mono);
    font-weight: 600;
    color: var(--text-strong);
  }
  .ft.mono {
    font-family: var(--font-mono);
    font-weight: 400;
  }

  .error {
    color: var(--error-text);
    padding: 16px 18px;
    margin: 0;
  }
  .cell {
    outline: none;
    position: relative;
  }
  /* Rows of a selection of several. */
  .cell.selected {
    background: var(--bg-select);
  }
  /* The grip of a row that moves in the text: at the left, on hover. */
  .rgrip {
    position: absolute;
    z-index: 2;
    left: 2px;
    top: 5px;
    width: 14px;
    height: 18px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
    cursor: grab;
    opacity: 0;
    transition: opacity 0.12s ease;
  }
  .rgrip :global(svg) {
    width: 14px;
    height: 14px;
  }
  .cell:hover > .rgrip {
    opacity: 1;
  }
  /* Title rows have no focus color, only hover; the keyboard's focus shows as a bar at the left. */
  .cell:focus-visible :global(.sec-h),
  .cell:focus-visible :global(.grp-h) {
    box-shadow: inset 2px 0 0 var(--accent);
  }
  /* No line under the last row of a group or section: the next title row follows; none at the top of the
     list. A little room before the next section shows where the groups belong. */
  .cell.before-sec :global(.row) {
    border-bottom-color: transparent;
  }
  .gap {
    height: 10px;
  }
  .cell.before-sec :global(.tr) {
    border-bottom-color: transparent;
  }
  /* The sideways bar of a table: spans the table in the content, its rail sticks to
     the bottom of what shows of it. */
  .tspan {
    position: absolute;
    z-index: 3;
    left: 0;
    right: 0;
    display: flex;
    flex-direction: column;
    justify-content: flex-end;
    pointer-events: none;
  }
  .tbar {
    position: sticky;
    bottom: 0;
    left: 0;
    flex: none;
  }
  .tbar :global(.ovs-thumb) {
    bottom: 2px;
    height: 4px;
  }
  .tbar :global(.ovs-thumb:hover),
  .tbar :global(.ovs-thumb.held) {
    height: 6px;
  }
  .cell.first :global(.sec-h) {
    border-top-color: transparent;
  }
  /* Rows reach across the whole width (hover, lines); their content starts at the indent. */
  .ind {
    --row-indent: var(--indent);
  }
  /* A row whose content is on the way: a bar in its height. */
  .pend {
    height: 27px;
    display: flex;
    align-items: center;
    padding: 0 var(--indent);
  }
  .pend .bone {
    width: 40%;
    height: 10px;
  }
  /* An entity's IRI line, clear of Expand All / Collapse All at its right. */
  .head {
    padding: 2px calc(var(--float-right, var(--scroll-guard)) + 56px) 4px var(--indent);
  }
  /* Title rows: the whole row folds, hover tints whatever background is beneath (focus too),
     the + shows on hover of an open section only, no line beneath, as wide as the rows. */
  .sec-h,
  .grp-h {
    display: flex;
    align-items: center;
    cursor: pointer;
    user-select: none;
  }
  .sec-h:hover,
  .grp-h:hover {
    background-image: linear-gradient(var(--hover-tint), var(--hover-tint));
  }
  .static, .static button { cursor: default; }
  /* Without a caret the title stays where it is: the caret keeps its room. */
  .car.ghost { visibility: hidden; }
  .sec-h {
    gap: 8px;
    height: 32px;
    padding: 0 var(--scroll-guard) 0 8px;
    border-top: 1px solid var(--border);
  }
  .sec-t,
  .grp-t {
    display: flex;
    align-items: center;
    align-self: stretch;
    background: none;
    border: 0;
    cursor: pointer;
  }
  .sec-t {
    gap: 7px;
    color: var(--text-strong);
    font-weight: 600;
    font-size: var(--size-ui);
    padding: 0 0 0 4px;
  }
  /* As wide as the section; its title starts where the section's does, its caret right beside it. */
  .grp-h {
    gap: 6px;
    height: 28px;
    padding: 0 var(--scroll-guard) 0 calc(var(--indent) - 20px);
  }
  .grp-t {
    gap: 6px;
    padding: 0 0 0 2px;
    font-size: var(--size-list);
    font-weight: 600;
    color: var(--text-muted);
  }
  .tt {
    margin-right: 2px;
  }
  .add {
    opacity: 0;
    pointer-events: none;
    transition: opacity 0.16s ease;
  }
  .sec-h.open:hover .add,
  .grp-h.open:hover .add,
  .sec-h.static:hover .add,
  .grp-h.static:hover .add,
  .add.show,
  .add:focus-visible {
    opacity: 1;
    pointer-events: auto;
  }
  .car {
    display: inline-flex;
    transition: transform 0.2s ease-out;
  }
  .car :global(svg) {
    width: 12px;
    height: 12px;
  }
  .car.rot {
    transform: rotate(90deg);
  }
  .cnt {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 20px;
    height: 18px;
    padding: 0 6px;
    border-radius: var(--radius-round);
    background: var(--bg-pill);
    box-shadow: inset 0 0 0 1px var(--border-pill);
    color: var(--text-soft);
    font-size: var(--size-badge);
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }
  .none-add {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    margin: 3px 0 3px calc(var(--indent) - 9px);
    height: 24px;
    padding: 0 8px;
    border: 1px dashed var(--border-field);
    border-radius: var(--radius-control);
    background: none;
    color: var(--text-faint);
    font-size: var(--size-list);
    cursor: pointer;
  }
  .none-add :global(svg) {
    width: 12px;
    height: 12px;
  }
  .none-add:hover {
    border-color: var(--accent);
    color: var(--text);
    background: var(--bg-add);
  }
</style>
