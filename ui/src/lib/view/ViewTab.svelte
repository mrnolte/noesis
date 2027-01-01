<!--
  Entity and ontology views share one virtual list. Patches preserve unchanged row objects, focus and
  editing; rerender events and large changes reload. Retargeting keeps the old content for STALE_MS.
  The title/IRI bar floats over the content, which keeps room for it.
  Folding animates insertion/removal and can reverse while closing; patches do not animate.
-->
<script lang="ts">
  import Plus from "../row/icons/Plus.svelte";
  import { onDestroy, onMount, tick, untrack } from "svelte";
  import type { Place } from "../actions/context";
  import { enterPlace, leavePlace } from "../actions/place.svelte";
  import { commands, type FieldTarget } from "../api/bindings";
  import { call } from "../api/core";
  import VirtualList from "../list/VirtualList.svelte";
  import Characteristics from "../row/Characteristics.svelte";
  import IriLine from "../row/IriLine.svelte";
  import OntologyEntry from "../row/OntologyEntry.svelte";
  import DeclarationPills from "../row/DeclarationPills.svelte";
  import StatementRow from "../row/StatementRow.svelte";
  import TableRow from "../row/TableRow.svelte";
  import RowBulb from "../problems/RowBulb.svelte";
  import UsageRow from "../row/UsageRow.svelte";
  import Splitter from "../drag/Splitter.svelte";
  import { icons } from "../icons";
  import type { Tab, Workspace } from "../shell/workspace.svelte";
  import { coreActions, fieldError, setTab } from "./context";
  import { FieldEdit } from "./fieldedits.svelte";
  import { estimate, levelOf, reachable, treePlaces, type Item } from "./flatten";
  import { badgeLetter } from "../kinds";
  import { pending, TYPE_MIN, type Arranged } from "./model";
  import { FOCUS } from "../shell/workspace.svelte";
  import { motion } from "../shell/tabbar";
  import ProgressBar from "../shell/ProgressBar.svelte";
  import Skeleton from "./Skeleton.svelte";
  import { columnKey, COLUMN_MIN, columnStyle as styleOf, grabBar as grab, RAIL, scrollsAlone, TABLES, tableBars, tableRangesOf, widest, type TableBar, type TableSpan } from "./tables.svelte";
  import { PROPERTY_COLUMN, resizeColumn, TYPE_COLUMN } from "./columns";
  import ViewTools from "./ViewTools.svelte";
  import ContextMenu, { menuAt, menuOf, type OpenMenu } from "../shell/ContextMenu.svelte";
  import type { MenuEntry } from "../shell/menu";
  import PickPopup from "../shell/PickPopup.svelte";
  import { popupContext } from "../popup/side.svelte";
  import { targetEntries, viewMenuContext } from "../actions/row";
  import type { MenuAction } from "./menus";
  import { FocusKeeper } from "./editing.svelte";
  import { STALE_MS, ViewState } from "./state.svelte";
  import { ViewFolding } from "./folding.svelte";
  import { ProblemNav } from "./problemnav.svelte";
  import { ViewKeys } from "./keys.svelte";
  import { oneStopPerRow } from "./stops";
  import { RowMoves } from "./rowmove.svelte";
  import { EMPTY_TARGET, enterEdits, keyTargets, menuTargets, runMenu as run, type MenuView } from "./targets";
  import type { VGroup } from "./model";
  import { msg, t, worded } from "../i18n/i18n.svelte";

  let { ws, tab: current }: { ws: Workspace; tab: Tab } = $props();

  const popups = popupContext();
  // The workspace of a tab stays the same for its life; the tab is read anew each time.
  // svelte-ignore state_referenced_locally
  const s = new ViewState(ws, () => current);
  const folds = new ViewFolding(s);
  const nav = new ProblemNav(s, popups);
  const core = coreActions(() => ws, s.revision);
  const running = s.running(core.run);
  // What changes the model goes to the target of the view shown; while another one is on its way, nothing goes.
  const actions: typeof core = {
    run: async (label, list) => s.live && running(label, list),
    copy: async (row) => {
      if (s.live) await core.copy(row);
    },
  };
  /** An edit begins in the view as it is now; it goes to its target also when the tab shows another one by then. */
  function open(of: FieldTarget): FieldEdit {
    const { shown, live, revision, settled } = s;
    return new FieldEdit(ws.session.fieldEdits, of, { live, revision, here: () => s.live && s.shown === shown, settled });
  }
  const keys = new ViewKeys(s, {
    run: actions.run,
    openMenu: (element, point) => openMenu(element, point),
    toggleFold: folds.toggleFold,
    keyContexts: (element) => (s.live ? keyTargets(element, menuView).map((t) => viewMenuContext(ws, current, t, runMenu)) : []),
  });
  const moves = new RowMoves(s, keys, (action) => runMenu(action));

  // Fields that close and rows that go hand the focus on.
  const keeper = new FocusKeeper(s.editing, {
    list: () => s.list?.element(),
    focus: (key) => void s.focusAt(s.indexOf(key)),
  });
  $effect.pre(() => {
    const items = s.items;
    const target = s.live ? s.shown : null;
    void s.editing.key;
    untrack(() => keeper.changing(items, target));
  });

  // What the template reads, by the names it reads them.
  const { rows, selection, tables, problems, editing } = s;
  const view = $derived(s.view);
  const items = $derived(s.items);
  const target = $derived(s.target);
  /** What the view shows: the target before, until the view of the next one is there. */
  let showing = $state.raw(untrack(() => current.target));
  $effect.pre(() => {
    if (s.live) showing = target;
  });
  const hidden = $derived(s.hidden);
  const overdue = $derived(s.overdue);
  const error = $derived(s.error);
  const list = $derived(s.list);
  const progress = $derived(s.progress);
  const shutting = folds.shutting;
  const { toggleFold, fromRow, addTo } = folds;
  const { step, jumpTo, jumpToKey } = nav;
  const stripe = $derived(nav.stripe);
  const { onpress, onkeydown } = keys;
  const { grip, dragRow, pickPill } = moves;
  const pill = $derived(moves.pillShown);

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

  /** The bar fades in and out, unless nothing is to move. */
  function fade(_node: HTMLElement) {
    const duration = motion() > 0 ? 120 : 0;
    return duration === 0 ? { duration } : { duration, css: (t: number) => `opacity:${t}` };
  }

  /** Where the pin lies in the bar, from its top, in px (`.fiw`). */
  const PIN_TOP = 3;
  /** Where the pin of the line in the list lies when last drawn: beneath the top of its item, and how far from the right
   *  edge of the view the line ends for it. The bar takes it over there, so that it stands still. */
  const UNMEASURED = { top: 5, right: 0 };
  let pinAt = $state.raw(UNMEASURED);
  /** What `pinAt` holds for: the target and the width of the view. */
  let pinOf = "";
  let editorElement: HTMLElement | undefined = $state();
  function measurePin() {
    const editor = editorElement?.getBoundingClientRect();
    if (!editor?.width) return;
    const now = `${current.key} ${editor.width}`;
    const tools = list?.element()?.querySelector(`.cell[data-key="${CSS.escape(anchorKey)}"] .iri .ftools [aria-pressed]`)?.closest(".ftools");
    const [cell, line, field] = [".cell", ".iri", ".fbw"].map((selector) => tools?.closest(selector)?.getBoundingClientRect());
    if (!tools || !cell?.height || !line || !field) {
      // The line is too far away to be drawn: in another width its place would take the room of the IRI in the bar.
      if (now !== pinOf) pinAt = UNMEASURED;
      return;
    }
    pinOf = now;
    const pin = tools.getBoundingClientRect();
    const next = { top: pin.top - cell.top, right: editor.right - line.right + field.right - pin.right };
    if (next.top !== pinAt.top || next.right !== pinAt.right) pinAt = next;
  }

  /** Whether the pin of the IRI line went above its place in the bar, or beneath the bar that is there anyway. */
  function restick() {
    if (ws.pinIri) measurePin();
    const at = s.indexOf(anchorKey);
    const top = list?.element()?.scrollTop ?? 0;
    const next = ws.pinIri && view !== null && (at < 0 || (list !== undefined && list.offset(at) + pinAt.top - PIN_TOP < top + reserve));
    if (next !== stuck) stuck = next;
  }

  $effect(() => {
    void items;
    void ws.pinIri;
    // What places the line in the list: the width of the view and of its toolbar.
    void tables.width;
    void toolsWidth;
    void tick().then(restick);
  });

  /** A double click on the IRI above the content: the IRI line comes into sight beneath the bar, the header opens. */
  async function toIri() {
    if (view?.head.kind === "Ontology" && current.folding.collapsed.has("header")) {
      current.folding.collapsed.delete("header");
      s.foldVersion++;
      await tick();
    }
    await tick();
    const at = s.indexOf(anchorKey);
    if (at < 0 || !list) return;
    list.scrollTo(Math.max(0, list.offset(at) - reserve));
    restick();
  }

  setTab({
    get ws() {
      return ws;
    },
    get subject() {
      return showing.type === "entity" ? showing.iri : null;
    },
    get doc() {
      return showing.type === "ontology" ? showing.doc : null;
    },
    get folding() {
      return current.folding;
    },
    get focus() {
      return current.focus;
    },
    tables,
    problems,
    pillMenu: (row, element) => void moves.openPillMenu(row, element),
    revision: s.revision,
    editing,
    ...actions,
    open,
    edit: (target, value) => open(target).send(value),
    typedWith: keys.typedWith,
    changeTypes: async (ids, type) => {
      if (!s.live) return { message: msg("view-loading-another"), range: null, part: "Field" };
      try {
        await call(commands.changeValueTypes(ids, type, s.revision()));
        return null;
      } catch (err) {
        return fieldError(err);
      }
    },
    refused: (field, text, error) => ws.notify({ kind: "warning", reported: true, text: msg("field-refused", { field, text, why: error.message }) }),
    valueTypes: (doc) => ws.session.valueTypes.get(doc, s.revision()),
    reload: () => void s.load(),
    toggle: folds.toggleRow,
    addNested: folds.addNested,
    adding: folds.adding,
    refold: folds.refold,
  });

  /** „+“ of the declarations: the editable ontologies that do not declare the entity yet. */
  function declareMenu(event: MouseEvent) {
    if (!view || !s.live || target.type !== "entity") return;
    const iri = target.iri;
    const key = current.key;
    const declaring = new Set<number>();
    for (const section of view.sections)
      for (const group of section.groups) if (group.id === "declarations") for (const entry of group.entries) if (entry.type === "row") declaring.add(entry.row.provenance.doc);
    // Every ontology of the project, the ones that cannot take it greyed out with the reason.
    const entries: MenuEntry[] = ws.infos().map((info): MenuEntry => {
      const editable = ws.documents.get(info.id)?.editable ?? info.origin.type === "Project";
      const has = declaring.has(info.id);
      return {
        kind: "item",
        label: ws.ontologyName(info.id),
        checked: has ? "✓" : "",
        disabled: has || !editable,
        title: has ? t("view-declares-already") : editable ? undefined : t("read-only"),
        run: () => {
          if (current.key === key) void call(commands.declareEntity(iri, info.id, s.revision())).catch((err) => ws.report(err));
        },
      };
    });
    menu = { entries, ...menuOf(event), label: t("view-declare-in") };
  }

  // The marks along the scroll bar follow the items, the problems and the height of the list, once it has settled.
  $effect(() => {
    void items;
    void problems.counted;
    void s.listHeight;
    void tick().then(nav.mark);
  });
  $effect(() => {
    void ws.rejected;
    nav.markRejected();
  });
  $effect(() => {
    void ws.pendingReveal;
    void view;
    void current.key;
    // A row's nested annotation path arrives with the first problem answer.
    if (ws.pendingReveal?.anchor?.type === "Row" && s.problems.pending && s.problems.loading) return;
    untrack(nav.revealPending);
  });

  // Rows folded away, filtered or deleted leave the selection; another target starts without one.
  $effect(() => {
    const kept = keys.selectableKeys;
    untrack(() => selection.retain(kept));
  });

  onMount(() => {
    const id = current.id;
    ws.movable.set(id, keys.movableIds);
    return () => {
      if (ws.movable.get(id) === keys.movableIds) ws.movable.delete(id);
    };
  });

  // At once, not after the event: the keys read the focused row right after. A focus that comes in is no removal in
  // the middle of an update.
  function onfocusin(event: FocusEvent) {
    enterPlace(place, event.currentTarget as Element);
    const node = (event.target as HTMLElement).closest<HTMLElement>("[data-focus]");
    if (node?.dataset.focus) s.focusOn(node.dataset.focus);
  }

  /** Edit › Show Quick Fixes (Alt+Enter) and Apply First Quick Fix act on the problems of the item in focus of the view
   *  that has the focus (or had it before a menu opened). */
  const place: Place = { quickFixes: { enabled: nav.problemsHere, show: nav.showFixesHere, applyFirst: nav.applyFirstFixHere } };
  onDestroy(() => leavePlace(place));

  function register(node: HTMLElement, key: string) {
    void node;
    return {
      destroy() {
        rows.delete(key);
      },
    };
  }

  const places = $derived(treePlaces(items));
  const tableRanges = $derived(tableRangesOf(items));
  /** In „Scroll Whole View“ the list is as wide as its widest table. */
  const listWidth = $derived(ws.wideTables === "Whole" ? widest(tableRanges.map((r) => r.id), ws.columns) : 0);
  /** The sideways bars of the tables that scroll on their own, in the content of the list: each spans its table and its
   *  rail sticks to the bottom of what shows of it. */
  const bars = $derived.by((): TableBar[] => {
    void tables.width;
    if (!scrollsAlone(ws.wideTables) || !list || tableRanges.length === 0) return [];
    const spans: TableSpan[] = tableRanges.map((r) => ({ id: r.id, top: list.offset(r.start) - reserve, bottom: list.offset(r.end) - reserve }));
    return tableBars(spans, tables);
  });
  /** Room below the content: about seven rows, at most half the view. */
  const tail = $derived(Math.min(7 * 27, Math.round(s.listHeight / 2)));
  const columnStyle = (group: VGroup) => styleOf(ws.columns, group);
  const grabBar = (event: PointerEvent, bar: TableBar) => grab(event, bar, tables);

  /** The group (or bare section) under the pointer: its „+“ shows while the pointer is on its title or its rows. */
  let hovered: string | null = $state(null);
  function owner(it: Item): string | null {
    if (it.type === "section") {
      const groups = view?.sections.find((sec) => sec.id === it.id)?.groups;
      if (it.id === "imports" && ws.compactEmptySections && groups?.every((group) => group.entries.length === 0)) return groups[0]?.id ?? null;
      return groups && groups.length === 1 && groups[0].bare ? groups[0].id : null;
    }
    return "group" in it ? it.group.id : null;
  }
  function onpointerover(event: PointerEvent) {
    const cell = (event.target as Element).closest<HTMLElement>("[data-owner]");
    const next = cell?.dataset.owner ?? null;
    if (next !== hovered) hovered = next;
  }

  /** Lock and tag of an entity only read-only ontologies declare, for its IRI line. */
  function importedOf(head: Arranged["head"]) {
    const from = head.importedFrom;
    return from ? { doc: from.doc.id, name: from.doc.name, title: from.title, tag: ws.tagClass(from.doc.id) } : null;
  }

  /** Whether the ontology this view shows can change. */
  const editableDoc = $derived(target.type === "ontology" && (ws.documents.get(target.doc)?.editable ?? false));

  // Context menus.
  let menu: OpenMenu | null = $state(null);

  function oncontextmenu(event: MouseEvent) {
    event.preventDefault();
    if (performance.now() - keys.keyboardMenu < 300) return;
    // A field being edited keeps the pointer for its text.
    if (editing.key !== null && (event.target as Element).closest("input, textarea, [contenteditable]")) return;
    openMenu(event.target as Element, { x: event.clientX, y: event.clientY });
  }

  const menuView: MenuView = {
    get ws() {
      return ws;
    },
    get view() {
      return s.view;
    },
    get target() {
      return s.target;
    },
    get items() {
      return s.items;
    },
    rowInfo: (key) => rows.get(key)?.menuInfo?.(),
    orderFor: moves.orderFor,
    selection,
    marked: () => keys.marked,
    selectionTarget: keys.selectionTarget,
  };

  function openMenu(element: Element | null, point: { x: number; y: number } | null) {
    if (!s.live) return;
    const targets = element ? menuTargets(element, menuView, point === null) : [];
    const parts = (targets.length > 0 ? targets : [EMPTY_TARGET]).map((t) => targetEntries(viewMenuContext(ws, current, t, runMenu)));
    const entries = parts.flatMap((part, i) => (i === 0 ? part : [{ kind: "separator" as const }, ...part]));
    menu = { entries, ...menuAt(point, element), label: t("menu-context") };
  }

  function runMenu(action: MenuAction) {
    if (!s.live) return;
    run(action, {
      ws,
      view: s.view,
      target: s.target,
      items: s.items,
      act: (key, what) => {
        const row = rows.get(key);
        if (row) row.act(what);
        // Out of sight, as the first row of a long selection can be.
        else void s.focusAt(s.indexOf(key)).then(() => rows.get(key)?.act(what));
      },
      deleteSelected: keys.deleteSelected,
      selectedRows: keys.selectedRows,
      selectedText: keys.selectedText,
      moveRow: moves.moveRow,
      addTo: folds.addTo,
      toggleFold: folds.toggleFold,
      popupAt: (node, at) => popups.showAt(node, at),
      listElement: () => s.list?.element(),
    });
  }

  /** The width of the toolbar over the first row, in px; 0 until measured. */
  let toolsWidth = $state(0);
  let toolbar: HTMLElement | undefined = $state();
  $effect(() => {
    if (!toolbar || typeof ResizeObserver === "undefined") return;
    const element = toolbar;
    const observer = new ResizeObserver(() => (toolsWidth = element.offsetWidth));
    observer.observe(element);
    return () => observer.disconnect();
  });
  /** Beside its label and the toolbar an IRI would have next to no room: it goes beneath them. */
  const narrow = $derived(tables.width > 0 && tables.width - toolsWidth < 430);

  // The width and height of the list: how far the tables scroll, where their bars lie.
  $effect(() => {
    const element = list?.element();
    if (!element) return;
    const size = () => {
      tables.width = element.clientWidth;
      s.listHeight = element.clientHeight;
    };
    size();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(size);
    observer.observe(element);
    return () => observer.disconnect();
  });

  $effect(() => {
    const element = list?.element();
    if (element) return oneStopPerRow(element);
  });

  // A new target after the first: load it.
  let loaded: string | null = null;
  $effect(() => {
    const key = current.key;
    untrack(() => {
      if (loaded !== null && loaded !== key) {
        // What is open is about the rows of the target before.
        menu = null;
        moves.pill = null;
        s.retarget();
      }
      loaded = key;
    });
  });

  // A new folding object from outside (rows that were open, restored once the core found them; another window): the
  // view folds again. The one it starts with is folded already.
  let foldingSeen = untrack(() => current.folding);
  $effect(() => {
    const now = current.folding;
    if (now === foldingSeen) return;
    foldingSeen = now;
    untrack(() => s.foldVersion++);
  });

  onMount(() => {
    void s.load();
    const { id } = current;
    const stop = ws.subscribe((event) => {
      void s.patch(event, performance.now());
    }, id);
    const stopIndex = ws.onIndexReady(() => void s.renamed(), id);
    // Every row can hold a name.
    const stopNames = ws.onNames(() => void s.load(), id);
    const stopOrder = ws.onOrder(() => {
      // The gap a row is dragged to is one of the order that showed.
      moves.stopDrag();
      s.reorder();
    }, id);
    // An ontology says how old the copies of its imports are.
    const stopImports = ws.onImportsAsked(() => {
      if (current.target.type === "ontology") void s.load();
    }, id);
    const stopProblems = ws.onDiagnostics(() => problems.changed(), id);
    ws.steppers.set(id, (forward) => void nav.step(forward));
    ws.views.set(id, {
      list: () => s.list,
      items: () => s.items,
      view: () => s.view,
      foldAll: folds.foldAll,
    });
    return () => {
      stop();
      stopIndex();
      stopNames();
      stopOrder();
      stopImports();
      stopProblems();
      ws.steppers.delete(id);
      problems.dispose();
      s.dispose();
      ws.views.delete(id);
    };
  });

  $effect(() => {
    if (list && current.scrollTop > 0) list.scrollTo(current.scrollTop);
  });

  $effect(() => {
    if (s.reordered && editing.row === null) untrack(s.reorder);
  });

  // The field whose row a change on disk took is left, for no field or for another one: the view shows what is on disk
  // now.
  $effect(() => {
    if (editing.taken !== null && editing.row !== editing.taken) {
      editing.taken = null;
      void s.load();
    }
  });
</script>

{#snippet border(name: string, key: string, min: number)}
  <Splitter
    axis="x"
    look="column"
    label={t("view-resize", { name })}
    title={t("view-resize-tip")}
    value={ws.columns[key]}
    {min}
    begin={(splitter) => resizeColumn(splitter, min, (width) => (ws.columns[key] = width))}
    reset={() => delete ws.columns[key]}
  />
{/snippet}

<div bind:this={editorElement} class="editor" class:narrow style:--view-tools={toolsWidth > 0 ? `${toolsWidth}px` : undefined} role="presentation" {onkeydown} {onfocusin} onpointerdowncapture={s.pressed} {onpointerover} {oncontextmenu} onpointerleave={() => (hovered = null)}>
  {#if view && !error && !overdue && floating}
    {@const head = view.head}
    <div class="float" class:stuck style:--line-right="{pinAt.right}px" transition:fade>
      {#if offBar}
        <!-- svelte-ignore a11y_no_static_element_interactions (the tab itself is the keyboard's way) -->
        <span class="who" ondblclick={() => ws.revealTab(current.id)}>
          <span class="kb kb-{head.kind}" title={head.kindLabel()}>{badgeLetter(head.kind)}</span>
          <span
            class="ft"
            class:mono={head.kind !== "Ontology"}
            title={[head.iri, head.titleSource()].filter(Boolean).join("\n")}>{head.title}</span
          >
        </span>
      {/if}
      {#if stuck}
        <!-- svelte-ignore a11y_no_static_element_interactions (the line in the list is the keyboard's way) -->
        <span class="fiw" ondblclick={(e) => !(e.target as HTMLElement).closest("button") && void toIri()}>
          <IriLine
            label={head.kind === "Ontology" ? t("ontology-iri") : t("iri")}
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
    <div class="vtools" bind:this={toolbar}><ViewTools {ws} tab={current} {hidden} {problems} onjump={(id) => void jumpTo(id)} onstep={(forward) => void step(forward)} /></div>
  {/if}
  {#if progress !== undefined && !error && !overdue}
    <div class="progress" transition:fade><ProgressBar value={progress} label={t("view-mapping")} track={false} /></div>
  {/if}
  {#if error}
    <p class="error" role="alert">{worded(error)}</p>
  {:else if !view || overdue}
    <!-- A new target waited `STALE_MS` with the old view already: the skeleton shows at once. -->
    <Skeleton shape={target.type === "ontology" ? "ontology" : "entity"} delay={overdue ? 0 : STALE_MS} />
  {:else}
    <VirtualList
      bind:this={s.list}
      {items}
      key={(it) => it.key}
      keep={editing.row}
      {estimate}
      onindexed={s.indexed}
      label={view.head.title}
      role="tree"
      pad={reserve}
      width={listWidth}
      onscrolled={(top) => {
        current.scrollTop = top;
        restick();
      }}
      onrange={(start, end) => {
        s.inSight = { start, end };
        s.fillSoon();
      }}
      {tail}
      marks={stripe}
      onmark={(key, stroke) => void jumpToKey(key, stroke)}
    >
      {#snippet item(it, i)}
        <!-- svelte-ignore a11y_no_noninteractive_tabindex (the items the keys stop at; others have none) -->
        <div
          class="cell"
          class:first={i === 0}
          class:before-sec={items[i + 1]?.type === "section" || items[i + 1]?.type === "group" || items[i + 1]?.type === "gap"}
          class:focused={current.focus === it.key}
          class:selected={keys.marked && selection.has(it.key)}
          onclickcapture={(e) => onpress(e, it)}
          data-owner={owner(it) ?? undefined}
          data-key={it.key}
          style={"group" in it ? columnStyle(it.group) : undefined}
          data-focus={reachable(it) ? it.key : undefined}
          tabindex={reachable(it) ? 0 : undefined}
          role={it.type === "gap" ? "none" : "treeitem"}
          aria-keyshortcuts={enterEdits(it, editableDoc) ? "Enter" : undefined}
          aria-level={it.type === "gap" ? undefined : levelOf(it)}
          aria-posinset={places.get(it.key)?.at}
          aria-setsize={places.get(it.key)?.of}
          aria-selected={reachable(it) ? selection.has(it.key) || (!keys.marked && current.focus === it.key) : undefined}
        >
          {#if current.focus === it.key && editing.key === null && it.type !== "gap"}
            <RowBulb ids={nav.idsHere} content={[it, problems.all]} onopen={nav.showFixesOf} />
          {/if}
          {#if it.type === "head" && view}
            <div class="ind head">
              <IriLine
                label={t("iri")}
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
            {@const bare = only && only.length === 1 && only[0].bare ? only[0] : it.id === "imports" && ws.compactEmptySections && only?.every((group) => group.entries.length === 0) ? only[0] : null}
            <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions (the title button is the keyboard's way) -->
            <div class="sec-h" class:open={it.open} class:static={!it.foldable} onclick={(e) => { if (it.foldable) fromRow(e, it.id); }}>
              <button type="button" class="sec-t" aria-expanded={it.foldable ? it.open : undefined} onclick={() => { if (it.foldable) toggleFold(it.id); }}>
                <span class="car" class:ghost={!it.foldable} class:rot={it.open && !shutting.has(it.id)}>{@html icons.caretRight}</span><span class="tt">{worded(it.title)}</span>
                {#if it.count !== null}<span class="cnt">{it.count}</span>{/if}
              </button>
              {#if bare && bare.add !== null && bare.add !== "Characteristic"}
                <button type="button" class="ib sm add" class:show={(it.open || !it.foldable) && hovered === bare.id} title={t("action-add-something", { what: worded(it.title) })} aria-label={t("action-add-something", { what: worded(it.title) })} onclick={() => addTo(bare.id)}><Plus /></button>
              {:else if bare && bare.id === "declarations" && target.type === "entity"}
                <button type="button" class="ib sm add" class:show={(it.open || !it.foldable) && hovered === bare.id} title={t("view-declare")} aria-label={t("view-declare")} aria-haspopup="menu" onclick={declareMenu}><Plus /></button>
              {/if}
            </div>
          {:else if it.type === "group"}
            <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions (the title button is the keyboard's way) -->
            <div class="grp-h" class:open={it.open} class:static={!it.foldable} onclick={(e) => { if (it.foldable) fromRow(e, it.group.id); }}>
              <button type="button" class="grp-t" aria-expanded={it.foldable ? it.open : undefined} onclick={() => { if (it.foldable) toggleFold(it.group.id); }}>
                <span class="car" class:ghost={!it.foldable} class:rot={it.open && !shutting.has(it.group.id)}>{@html icons.caretRight}</span><span class="tt">{worded(it.group.title)}</span>
                {#if it.count !== null}<span class="cnt">{it.count}</span>{/if}
              </button>
              {#if it.group.add !== null}
                <button type="button" class="ib sm add" class:show={(it.open || !it.foldable) && hovered === it.group.id} title={t("action-add-something", { what: worded(it.group.title) })} aria-label={t("action-add-something", { what: worded(it.group.title) })} onclick={() => addTo(it.group.id)}><Plus /></button>
              {:else if it.group.id === "declarations" && target.type === "entity"}
                <button type="button" class="ib sm add" class:show={(it.open || !it.foldable) && hovered === it.group.id} title={t("view-declare")} aria-label={t("view-declare")} aria-haspopup="menu" onclick={declareMenu}><Plus /></button>
              {/if}
            </div>
          {:else if it.type === "annotationHead"}
            <div class="ann-head" role="group" aria-label={t("view-annotation-columns")}>
              {#each [{ title: t("row-property"), key: PROPERTY_COLUMN, min: COLUMN_MIN }, { title: t("row-type"), key: TYPE_COLUMN, min: TYPE_MIN }] as column (column.key)}
                <span class="ann-th">{column.title}{@render border(column.title, column.key, column.min)}</span>
              {/each}
              <span>{t("row-value")}</span>
            </div>
          {:else if it.type === "thead"}
            <TableRow table={it.group.id} head label={t("view-columns", { name: worded(it.group.title) })}>
              {#each TABLES[it.group.id] ?? [] as column, c (c)}
                {@const key = columnKey(it.group.id, c)}
                <span class="td th-cell" class:num={column.num}
                  >{#if column.title !== null}{worded(column.title)}{@render border(worded(column.title), key, COLUMN_MIN)}{/if}</span
                >
              {/each}
            </TableRow>
          {:else if it.type === "entry"}
            {#snippet handle()}
              <span class="rgrip" role="presentation" title={t("view-reorder-tip")} onpointerdown={(e) => dragRow(e, it)}>{@html icons.grip}</span>
            {/snippet}
            {@const movable = grip(it)}
            {#if movable && it.entry.type !== "import"}{@render handle()}{/if}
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
                <!-- The keys of these rows are alike in every ontology: a draft must not reach the next one. -->
                {#key showing}
                  <OntologyEntry
                    importGrip={movable && it.entry.type === "import" ? handle : undefined}
                    bind:this={
                      () => undefined,
                      (component) => {
                        if (component) rows.set(it.key, component);
                      }
                    }
                    entry={it.entry}
                  />
                {/key}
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
                {#key showing}
                  <OntologyEntry entry={null} adding />
                {/key}
              {:else}
                <StatementRow mode="add" group={it.group} />
              {/if}
            </div>
          {:else if it.type === "addNested"}
            <div class="ind"><StatementRow mode="addNested" row={it.row} to={it.to} depth={it.depth} /></div>
          {:else if it.type === "gap"}
            <div class="gap"></div>
          {:else if it.type === "empty"}
            <button type="button" class="none-add" onclick={() => addTo(it.group.id)}>
              <Plus /> {t("action-add-something", { what: worded(it.group.title) })}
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
  {#if pill}<PickPopup heading={pill.heading} targets={pill.targets} extra={pill.extra} anchor={pill.anchor} onpick={pickPill} onclose={() => (moves.pill = null)} />{/if}
</div>

<style>
  /* The splitter of a column stands at its right. */
  .th-cell {
    position: relative;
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
  .editor {
    /* Where the text of title rows and rows starts: section, group and row alike. */
    --indent: 31px;
    /* The toolbar at the top right, until it is measured. */
    --view-tools: 50px;
    /* What lies clear of it ends this far from the right edge. */
    --beside-tools: calc(var(--float-right, var(--scroll-guard)) + var(--view-tools) + 6px);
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
    /* Clear of the toolbar at its right, and as far from it as the line in the list. */
    padding: 0 max(var(--beside-tools), var(--line-right)) 0 12px;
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
    align-self: flex-start;
    padding-top: 3px;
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
  /* What hangs beneath a field lies over the rows that follow. */
  .cell:has(:global([contenteditable])) {
    z-index: 2;
  }
  /* Rows of a selection of several. */
  .cell.selected {
    /* A chosen row keeps its color under the pointer; its buttons take the tint. */
    --row-tint: transparent;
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
  :global(.mk) .rgrip {
    position: static;
    margin-right: 4px;
  }
  .cell:hover .rgrip {
    opacity: 1;
  }
  /* The light bulb of the row in focus: between its grip and its text. */
  .cell > :global(.fix-bulb) {
    position: absolute;
    z-index: 2;
    left: 13px;
    top: 6px;
  }
  /* The focus shows as a bar at the left of its row; the tint of the current row stays when the focus is elsewhere. */
  .cell:focus-visible::after,
  .cell.focused:focus-within:has(:global(:is(.row, .tr)))::after {
    content: "";
    position: absolute;
    top: 0;
    bottom: 0;
    left: 0;
    width: 2px;
    background: var(--focus);
    pointer-events: none;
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
  /* An entity's IRI line, clear of the toolbar at its right; in a narrow view only its label stands beside that. */
  .head {
    padding: 2px var(--beside-tools) 4px var(--indent);
  }
  .narrow .head {
    --iri-tools-right: calc(var(--beside-tools) - var(--scroll-guard));
    padding-right: var(--scroll-guard);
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
    background-image: linear-gradient(var(--row-tint, var(--hover-tint)), var(--row-tint, var(--hover-tint)));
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
