<!--
  Entity trees show the core's asserted hierarchy, grouped by kind or with one kind at the top. A click previews an
  entity; double click or Enter opens its tab. The active tab is marked, imported entities show a lock, and origin
  styling follows the current ontology. Filters search labels and short names; menus create, open or delete entities.
-->
<script lang="ts">
  import { onMount } from "svelte";
  import { commands, type EntityKindDto, type EntityNode } from "../api/bindings";
  import { call } from "../api/core";
  import { icons } from "../icons";
  import { entityScope, everything, filters, scopeLabel, scopeMenu } from "../shell/scope";
  import type { Selection, Workspace } from "../shell/workspace.svelte";
  import { badgeLetter, shownName } from "../view/model";
  import { TOOLS, type ToolId, type ToolLayout } from "./layout.svelte";
  import Hit from "./Hit.svelte";
  import ToolWindow from "./ToolWindow.svelte";
  import TreeView from "./TreeView.svelte";
  import { TreeModel, type TreeRow } from "./tree.svelte";
  import ContextMenu, { menuAt, type OpenMenu } from "../shell/ContextMenu.svelte";
  import { entityMenu, kindMenu, newEntityContext, newEntityTitle, type EntityMenuAction } from "./menus";
  import { startDrag, type DropTarget, type Point } from "../drag/drag.svelte";
  import type { TabDrop } from "../shell/tabdrop";
  import { treeDrop, type DraggedEntity, type TreeDrop, type TreeOver } from "./treedrop";

  let {
    ws,
    layout,
    id = "entities",
    locate: request = null,
    onlocated,
  }: {
    ws: Workspace;
    layout: ToolLayout;
    /** `entities`, or the tool window of one kind: its entities at the top, without the
     *  level of kinds. */
    id?: ToolId;
    /** „Select in Entities Window“ from a tab: the entity to open the tree down to. */
    locate?: { iri: string } | null;
    onlocated?: () => void;
  } = $props();
  /** The top level has come: a request to locate can be served. */
  let loaded = $state(false);

  /** A kind with its count, or an entity. */
  type Item = { type: "kind"; kind: EntityKindDto; count: number } | { type: "entity"; node: EntityNode };

  const KIND_TITLES: Record<EntityKindDto, string> = {
    Class: "Classes",
    ObjectProperty: "Object Properties",
    DataProperty: "Data Properties",
    AnnotationProperty: "Annotation Properties",
    NamedIndividual: "Individuals",
    Datatype: "Datatypes",
  };

  /** The kind of a tool window of one kind; `null` for Entities. */
  const only: EntityKindDto | null = TOOLS.find((t) => t.id === id)?.kind ?? null;
  const title = TOOLS.find((t) => t.id === id)?.title ?? "Entities";

  /** What the tree lists: the filter of this tool window or the global one. */
  const setting = $derived(ws.treeScope(id));
  const scope = $derived(entityScope(setting, ws.current));
  const filterMenu = $derived(
    scopeMenu(
      "Filter Entities by Ontology",
      setting,
      (next) => ws.setToolScope(id, next),
      () => ws.chooseOntologies("Show Entities Declared In", () => ws.treeScope(id), (next) => ws.setToolScope(id, next)),
      ws.infos().length === 0,
    ),
  );

  /** The sign in the head while the taxonomy leaves entities out. */
  const filtered = $derived(
    filters(setting)
      ? {
          label: scopeLabel(setting, (doc) => ws.ontologyName(doc)),
          title: `Only Entities Declared in ${scopeLabel(setting, (doc) => ws.ontologyName(doc))}`,
          onclear: () => ws.setToolScope(id, everything()),
        }
      : null,
  );

  const model = new TreeModel<Item>({
    children: async (item, offset, limit) => {
      if (item === null && only === null) {
        const kinds = (await call(commands.entityKinds(scope))).kinds.map((k): Item => ({ type: "kind", kind: k.kind, count: k.count }));
        return { nodes: kinds.slice(offset, offset + limit), total: kinds.length };
      }
      const page =
        item === null
          ? await call(commands.entityChildren(scope, only as EntityKindDto, null, offset, limit))
          : item.type === "kind"
            ? await call(commands.entityChildren(scope, item.kind, null, offset, limit))
            : await call(commands.entityChildren(scope, item.node.kind, item.node.iri, offset, limit));
      return { nodes: page.nodes.map((node): Item => ({ type: "entity", node })), total: page.total };
    },
    id: (item) => (item.type === "kind" ? `kind:${item.kind}` : item.node.iri),
    expandable: (item) => (item.type === "kind" ? item.count > 0 : item.node.children > 0),
    filter: async (text, limit) => {
      const found = await call(commands.entityFilter(scope, text, limit, only));
      return { nodes: found.nodes.map((node) => ({ type: "entity", node })), total: found.total };
    },
  });

  const active = $derived(ws.tab(ws.active)?.target);
  /** The entity of the active tab, if this tree shows its kind: what „Locate“ finds. */
  const locatable = $derived.by(() => {
    const tab = ws.tab(ws.active);
    if (tab?.target.type !== "entity") return null;
    if (only !== null && tab.kind !== only) return null;
    return tab.target.iri;
  });
  /** The focused row, if it can open: what „Expand Selected“ opens. */
  const expandable = $derived(model.rows.some((r) => r.key === model.selected && r.expandable));
  const found = $derived(model.filtered ? `${model.filtered.total} found` : "");

  function activate(row: TreeRow<Item>) {
    const item = row.node;
    if (!item) return;
    if (item.type === "kind") void model.toggle(row);
    else {
      ws.lastKind = item.node.kind;
      ws.openTab({ type: "entity", iri: item.node.iri }, shownName(item.node), item.node.kind);
    }
  }

  let menu: OpenMenu | null = $state(null);

  /** The focused entity, for „+“. */
  const focused = $derived.by(() => {
    const item = model.selected === null ? null : model.nodeOf(model.selected);
    return item?.type === "entity" ? { iri: item.node.iri, kind: item.node.kind, name: shownName(item.node) } : null;
  });
  /** What „+“ makes. */
  const creates = $derived(newEntityContext(focused, only ?? ws.lastKind));

  /** The selected entities, in the order of the tree. */
  function selectedNodes(): EntityNode[] {
    return model.selectedRows().flatMap((row) => (row.node?.type === "entity" ? [row.node.node] : []));
  }

  /** The context menu of `row`: of its kind, or of the selected entities. */
  function openMenu(row: TreeRow<Item>, point: { x: number; y: number } | null, element: HTMLElement) {
    const item = row.node;
    if (!item) return;
    const entries = item.type === "kind" ? kindMenu(item.kind, runMenu) : entityMenu(selectedNodes(), (action) => runMenu(action));
    menu = { entries, ...menuAt(point, element), label: "Entities" };
  }

  function runMenu(action: EntityMenuAction) {
    const nodes = selectedNodes();
    switch (action.type) {
      case "open":
        for (const node of nodes) ws.openTab({ type: "entity", iri: node.iri }, shownName(node), node.kind);
        break;
      case "openRight":
        if (nodes[0]) ws.openToTheRight({ type: "entity", iri: nodes[0].iri });
        break;
      case "copyIris":
        void navigator.clipboard.writeText(nodes.map((n) => n.iri).join("\n")).catch(report);
        break;
      case "newBelow":
        if (nodes[0]) ws.requestNewEntity({ type: "below", kind: action.kind, parent: nodes[0].iri, name: shownName(nodes[0]) });
        break;
      case "newOfKind":
        ws.requestNewEntity({ type: "kind", kind: action.kind });
        break;
      case "delete":
        ws.requestDelete(
          nodes.map((n) => n.iri),
          nodes.map((n) => shownName(n)),
        );
        break;
    }
  }

  /** The others of a selection of several that `row` is part of, for a drag of all of them. */
  function othersOf(row: TreeRow<Item>): Selection[] {
    if (!model.selection.many || !model.selection.has(row.key)) return [];
    return model
      .selectedRows()
      .filter((r) => r.key !== row.key)
      .flatMap((r) => opened(r) ?? []);
  }

  /** The entity of the row `key` with the parent it is shown under, for a drag in the tree. */
  function draggedOf(row: TreeRow<Item>): DraggedEntity | null {
    if (row.node?.type !== "entity") return null;
    const parent = row.parent === null ? null : model.nodeOf(row.parent);
    return { iri: row.node.node.iri, kind: row.node.node.kind, from: parent?.type === "entity" ? parent.node.iri : null };
  }

  /** What the pointer is over in this tree, if it is over it. */
  function overAt(point: Point): { over: TreeOver | null; element: HTMLElement } | null {
    const hit = document.elementFromPoint(point.x, point.y);
    const tree = hit?.closest<HTMLElement>(`[data-tree="${CSS.escape(title)}"]`);
    if (!hit || !tree) return null;
    const element = hit.closest<HTMLElement>(".trow[data-key]");
    if (!element) return { over: only !== null ? { type: "top", kind: only } : null, element: tree };
    const item = model.nodeOf(element.dataset.key ?? "");
    if (item?.type === "kind") return { over: { type: "top", kind: item.kind }, element };
    if (item?.type === "entity") return { over: { type: "entity", iri: item.node.iri, kind: item.node.kind, name: shownName(item.node) }, element };
    return { over: null, element };
  }

  type Dropped = { type: "tree"; drop: TreeDrop } | { type: "editor"; drop: TabDrop };

  /** A press on `row`: a drag within the tree changes the hierarchy, into the editor it opens
   *  tabs. A row of a selection of several takes the others along. */
  function drag(event: PointerEvent, row: TreeRow<Item>) {
    const shown = opened(row);
    if (!shown) return;
    const rowsDragged = model.selection.many && model.selection.has(row.key) ? model.selectedRows() : [row];
    const dragged = rowsDragged.flatMap((r) => draggedOf(r) ?? []);
    const more = othersOf(row);
    const label = more.length > 0 ? `${shown.title} +${more.length}` : (shown.title ?? "");
    const kind = shown.kind ?? "Class";
    startDrag<Dropped>(
      event,
      { title: label, icon: badgeLetter(kind), badge: `kb-${kind}` },
      (point): DropTarget<Dropped> | null => {
        const at = overAt(point);
        if (at !== null) {
          const drop = treeDrop(dragged, at.over, point.copy ?? false);
          if (drop === null) return null;
          const r = at.element.getBoundingClientRect();
          return { value: { type: "tree", drop }, label: drop.label, preview: { x: r.x, y: r.y, w: r.width, h: r.height } };
        }
        const editor = ws.editorDrop?.find(point) ?? null;
        return editor && { ...editor, value: { type: "editor", drop: editor.value } };
      },
      (target) => {
        const value = target.value;
        if (value.type === "tree") void reparent(dragged, value.drop);
        else {
          ws.editorDrop?.drop(value.drop, [shown, ...more]);
        }
      },
    );
  }

  async function reparent(dragged: DraggedEntity[], drop: TreeDrop) {
    try {
      await call(
        commands.reparent(
          dragged.map((d) => ({ kind: d.kind, child: d.iri, from: d.from })),
          drop.to,
          drop.copy,
          ws.revision,
        ),
      );
    } catch (err) {
      report(err);
    }
  }

  /** What a row shows, for a tab. */
  function opened(row: TreeRow<Item>): Selection | null {
    const item = row.node;
    return item?.type === "entity" ? { target: { type: "entity", iri: item.node.iri }, title: shownName(item.node), kind: item.node.kind } : null;
  }

  function report(err: unknown) {
    ws.report(err);
  }

  /** Opens the tree down to the first place of `iri` (as the core gives it) and selects it; a filter goes first. */
  async function reveal(iri: string) {
    const where = await call(commands.entityPath(scope, iri));
    if (!where) return;
    if (only === null) await model.revealPlaces([`kind:${where.kind}`, ...where.path], [0, ...where.places]);
    else if (where.kind === only) await model.revealPlaces(where.path, where.places);
  }

  $effect(() => {
    const iri = request?.iri;
    if (iri === undefined || !loaded) return;
    onlocated?.();
    void reveal(iri).catch(report);
  });

  // Another filter, or another current ontology (bold and italic follow it): the tree is read again.
  let listed: string | null = null;
  $effect(() => {
    const now = JSON.stringify(scope);
    const before = listed;
    listed = now;
    if (before === null || now === before) return;
    if (loaded) void model.refresh().catch(report);
  });

  onMount(() => {
    // Its state is kept while it is rebuilt (another mode) and with the UI state.
    ws.treeModels.set(id, model);
    model
      .load()
      .then(async () => {
        const kept = ws.trees[id];
        if (kept) await model.restore(kept.open, kept.selected, kept.selection ?? [], kept.places ?? {});
      })
      .catch(report)
      // Shown as far as it came: Locate and the refreshes work from here on also after an error.
      .finally(() => (loaded = true));
    let timer: ReturnType<typeof setTimeout> | null = null;
    // The index follows the model; many quick changes (typing) are one refresh.
    const stop = ws.subscribe(() => {
      if (timer) clearTimeout(timer);
      timer = setTimeout(() => model.refresh().catch(report), 150);
    });
    return () => {
      ws.trees[id] = model.snapshot();
      ws.treeModels.delete(id);
      model.dispose();
      stop();
      if (timer) clearTimeout(timer);
    };
  });

  /** The tree, which takes the focus of the window. */
  let treeView: { element(): HTMLElement | undefined } | undefined = $state();
</script>

<ToolWindow {id} {title} {layout} filterable focus={() => treeView?.element()} {found} query={model.filtered?.text ?? ""} menuTop={filterMenu} {filtered} onfilter={(text) => void model.filter(text).catch(report)}>
  {#snippet tools()}
    <!-- „+“ makes something below the focused entity, else of the kind chosen last or of this tool window. -->
    <button
      type="button"
      class="ib sm"
      aria-label={newEntityTitle(creates)}
      title={newEntityTitle(creates)}
      disabled={ws.project === null}
      onclick={() => ws.requestNewEntity(creates)}>{@html icons.plus}</button
    >
    <button
      type="button"
      class="ib sm"
      aria-label="Locate Current Entity"
      title="Locate Current Entity"
      disabled={locatable === null}
      onclick={() => locatable !== null && void reveal(locatable).catch(report)}>{@html icons.locate}</button
    >
    <button
      type="button"
      class="ib sm"
      aria-label="Expand Selected"
      title="Expand Selected"
      disabled={!expandable}
      onclick={() => model.selected !== null && void model.expandAll(model.selected).catch(report)}>{@html icons.expandAll}</button
    >
    <button type="button" class="ib sm" aria-label="Collapse All" title="Collapse All" onclick={() => model.collapseAll()}
      >{@html icons.collapseAll}</button
    >
  {/snippet}
  <TreeView
    bind:this={treeView}
    {model}
    label={title}
    empty={filters(setting) ? "No Entities Match the Filter" : ""}
    onactivate={activate}
    onselect={(row) => {
      const shown = opened(row);
      if (row.node?.type === "entity") ws.lastKind = row.node.node.kind;
      if (shown) ws.select(shown.target, shown.title, shown.kind);
    }}
    ondragrow={drag}
    onmenu={openMenu}
    ondelete={() => {
      if (selectedNodes().length > 0) runMenu({ type: "delete" });
    }}
    current={(item) => item.type === "entity" && active?.type === "entity" && active.iri === item.node.iri}
  >
    {#snippet content(item)}
      {#if item.type === "kind"}
        <span class="tt grp">{KIND_TITLES[item.kind]}</span>
        <span class="tright"><span class="n">{item.count}</span></span>
      {:else}
        <span class="kb kb-{item.node.kind}" aria-hidden="true">{badgeLetter(item.node.kind)}</span>
        <span class="tt" class:ro={item.node.imported} class:own={ws.markOrigin && item.node.origin === "Current"} class:out={ws.markOrigin && item.node.origin === "Outside"} data-iri={item.node.iri} title={item.node.shown.text === item.node.name ? undefined : item.node.name}
          ><Hit text={shownName(item.node)} query={model.filtered?.text} /></span
        >
        {#if item.node.imported}<span class="tright"
            ><span class="lk" title="Imported, Read-Only" aria-label="Imported, Read-Only">{@html icons.lock}</span></span
          >{/if}
      {/if}
    {/snippet}
  </TreeView>
</ToolWindow>
{#if menu}<ContextMenu {menu} onclose={() => (menu = null)} />{/if}

<style>
  .tt {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .tt.grp {
    color: var(--text-soft);
  }
  .tt.ro {
    color: var(--text-soft);
  }
  /* Declared in the current ontology: bold; in no ontology of its import closure: italic. */
  .tt.own {
    font-weight: 600;
  }
  .tt.out {
    font-style: italic;
  }
  .tright {
    margin-left: auto;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding-left: 8px;
  }
  .n {
    font-size: var(--size-small);
    color: var(--text-faint);
  }
  .lk {
    display: inline-flex;
    color: var(--text-faint);
  }
  .lk :global(svg) {
    width: 11px;
    height: 11px;
  }
</style>
