<!--
  The Project tool window: the project folder with avatar, name and grey path, below it
  the files as the core sorts them into folders, ontologies, catalogs and other files. Ontologies show whether they
  are read-only and current; a double click (Enter) on a loaded one opens its tab, on any other file (catalogs,
  ontologies that do not load) a text tab; a click shows it in the preview tab. Files that
  come and go arrive as FilesChanged. Ctrl+F filters by file name. Files dragged from the
  Explorer light up the folder they would be copied into. After the project folder, the
  loaded files outside it: „External Files“ and „Online Resources“, each only when not empty, read-only.
-->
<script lang="ts">
  import { onMount } from "svelte";
  import { commands, type ExternalEntry, type ExternalFiles, type FileEntry } from "../api/bindings";
  import { call } from "../api/core";
  import { Requests } from "../async/requests";
  import { icons } from "../icons";
  import Avatar from "../shell/Avatar.svelte";
  import { ago } from "../row/resolution";
  import { dragToEditor } from "../shell/rowdrag";
  import type { Selection, Workspace } from "../shell/workspace.svelte";
  import Hit from "./Hit.svelte";
  import type { ToolLayout } from "./layout.svelte";
  import ToolWindow from "./ToolWindow.svelte";
  import TreeView from "./TreeView.svelte";
  import { TreeModel, type TreeRow } from "./tree.svelte";
  import ContextMenu, { menuAt, type OpenMenu } from "../shell/ContextMenu.svelte";
  import { fileMenu, newFileMenu, type FileMenuAction } from "./menus";

  let {
    ws,
    layout,
    locate: request = null,
    onlocated,
  }: {
    ws: Workspace;
    layout: ToolLayout;
    /** „Select in Project Window“ from a tab: selects the file of this document, once loaded; or the file
     *  `path` (absolute; „Focus in Project View“). */
    locate?: { doc: number } | { path: string } | null;
    onlocated?: () => void;
  } = $props();
  /** The project folder shows: the tree can open down to a file. */
  let loaded = $state(false);
  let refreshing: string[] = $state([]);
  async function refreshWeb(iri: string) {
    if (refreshing.includes(iri)) return;
    refreshing = [...refreshing, iri];
    try {
      await call(commands.refreshImport(iri));
      await model.refresh();
    } catch (err) {
      ws.report(err);
    } finally {
      refreshing = refreshing.filter((item) => item !== iri);
    }
  }

  /** The project folder, or a file or folder in it; a group of loaded files outside it, or one of those. */
  type Item =
    | { type: "root"; root: string }
    | { type: "file"; entry: FileEntry }
    | { type: "group"; group: "files" | "web"; entries: ExternalEntry[] }
    | { type: "external"; entry: ExternalEntry; web: boolean };

  const ROOT = "root";

  /** The groups of loaded files outside the project folder that are not empty. */
  function groups(external: ExternalFiles): Item[] {
    const out: Item[] = [];
    if (external.files.length > 0) out.push({ type: "group", group: "files", entries: external.files });
    if (external.web.length > 0) out.push({ type: "group", group: "web", entries: external.web });
    return out;
  }

  const model = new TreeModel<Item>({
    children: async (item, offset, limit) => {
      if (item === null) {
        if (!ws.project) return { nodes: [], total: 0 };
        const root: Item = { type: "root", root: ws.project.root };
        const external = await call(commands.projectExternal()).catch(() => null);
        const top = [root, ...(external ? groups(external) : [])];
        return { nodes: top.slice(offset, offset + limit), total: top.length };
      }
      if (item.type === "group") {
        const nodes: Item[] = item.entries.map((entry) => ({ type: "external", entry, web: item.group === "web" }));
        return { nodes: nodes.slice(offset, offset + limit), total: nodes.length };
      }
      const folder = item.type === "file" ? item.entry.path : "";
      const list = await call(commands.projectFiles(folder));
      return { nodes: list.entries.slice(offset, offset + limit).map((entry) => ({ type: "file", entry })), total: list.entries.length };
    },
    id: (item) =>
      item.type === "root" ? ROOT : item.type === "group" ? `external:${item.group}` : item.type === "external" ? `ext:${item.entry.path}` : item.entry.path,
    // An empty folder has nothing to open.
    expandable: (item) =>
      item.type === "root" || item.type === "group" || (item.type === "file" && item.entry.kind === "Folder" && item.entry.has_children),
    filter: async (text, limit) => {
      const found = await call(commands.projectFilesFilter(text, limit));
      return { nodes: found.entries.map((entry) => ({ type: "file", entry })), total: found.total };
    },
  });

  const active = $derived(ws.tab(ws.active)?.target);
  const found = $derived(model.filtered ? `${model.filtered.total} found` : "");

  function activate(row: TreeRow<Item>) {
    const item = row.node;
    if (!item) return;
    if (item.type === "external") ws.openTab({ type: "ontology", doc: item.entry.doc });
    else if (item.type === "file" && item.entry.doc !== null) ws.openTab({ type: "ontology", doc: item.entry.doc });
    else if (item.type === "file" && item.entry.kind !== "Folder") void ws.openFile(item.entry.path);
    else if (row.expandable) void model.toggle(row);
  }

  /** The file the active tab shows, or the file of `doc`: a text tab's path as the tab holds it, an ontology's path. */
  function fileOf(doc: number | null = active?.type === "ontology" ? active.doc : null): string | null {
    if (doc === null) return active?.type === "file" ? active.path : null;
    return ws.infos().find((d) => d.id === doc)?.path ?? null;
  }

  /** The row of `doc` under „External Files“ or „Online Resources“, with its place, if it is one of those. */
  function externalPlace(doc: number | null = active?.type === "ontology" ? active.doc : null): { ids: string[]; places: number[] } | null {
    if (doc === null) return null;
    for (const [at, root] of model.roots.entries()) {
      if (root.type !== "group") continue;
      const place = root.entries.findIndex((e) => e.doc === doc);
      if (place < 0) continue;
      const entry = root.entries[place];
      return { ids: [`external:${root.group}`, `ext:${entry.path}`], places: [at, place] };
    }
    return null;
  }

  /** Opens the folders down to the project file `path` (relative to the project folder or absolute) where the core
   *  finds it, and selects it; `false` if it is not in the project. */
  async function revealFile(path: string): Promise<boolean> {
    const where = await call(commands.projectFilePath(path));
    if (!where) return false;
    const root = Math.max(0, model.roots.findIndex((r) => r.type === "root"));
    await model.revealPlaces([ROOT, ...where.path], [root, ...where.places]);
    return true;
  }

  /** „Locate Current File“: opens the folders down to the file of the active tab (or of `doc`) and selects it; a file
   *  outside the project folder under its group. */
  async function locate(doc?: number) {
    const file = doc === undefined ? fileOf() : fileOf(doc);
    if (file !== null && (await revealFile(file))) return;
    const external = doc === undefined ? externalPlace() : externalPlace(doc);
    if (external) await model.revealPlaces(external.ids, external.places);
  }

  // Whether „Locate Current File“ finds the file of the active tab: the core says whether it is in the project.
  // Asked again when files come and go; until the answer comes the button stays as it was.
  const locating = new Requests();
  let locatable = $state(false);
  let filesChanged = $state(0);
  $effect(() => {
    void filesChanged;
    const file = fileOf();
    const external = externalPlace() !== null;
    const ticket = locating.next();
    if (file === null || external) {
      locatable = external;
      return;
    }
    call(commands.projectFilePath(file))
      .then((where) => {
        if (ticket.current) locatable = where !== null;
      })
      .catch(() => {});
  });

  /** What a row shows in a tab: a loaded ontology, any other file as text; nothing for a folder. */
  function opened(row: TreeRow<Item>): Selection | null {
    const item = row.node;
    if (item?.type === "external") return { target: { type: "ontology", doc: item.entry.doc }, kind: "Ontology" };
    if (item?.type !== "file" || item.entry.kind === "Folder") return null;
    if (item.entry.doc === null) return { target: { type: "file", path: item.entry.path }, kind: "File" };
    return { target: { type: "ontology", doc: item.entry.doc }, kind: "Ontology" };
  }

  /** The folder of the absolute `path`. */
  function folderOf(path: string): string {
    const at = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
    return at > 0 ? path.slice(0, at) : path;
  }

  function report(err: unknown) {
    ws.report(err);
  }

  let menu: OpenMenu | null = $state(null);

  /** The selected files and folders (not the project folder), in the order of the tree. */
  function selectedEntries(): FileEntry[] {
    return model.selectedRows().flatMap((row) => (row.node?.type === "file" ? [row.node.entry] : []));
  }

  /** „New …“ in the folder of the focused row. */
  function newFile(kind: import("../api/bindings").NewFileKind) {
    const item = model.selected === null ? null : model.nodeOf(model.selected);
    const folder = item?.type === "file" ? item.entry.new_file_folder : "";
    ws.dialog.replace({ type: "newFile", value: { kind, folder } });
  }

  function openMenu(_row: TreeRow<Item>, point: { x: number; y: number } | null, element: HTMLElement) {
    const entries = fileMenu(
      selectedEntries().map((e) => ({ path: e.path, folder: e.kind === "Folder" })),
      runMenu,
    );
    if (entries.length > 0) menu = { entries, ...menuAt(point, element), label: "Project" };
  }

  function runMenu(action: FileMenuAction) {
    const entries = selectedEntries();
    switch (action.type) {
      case "open":
        for (const entry of entries) {
          if (entry.kind === "Folder") continue;
          if (entry.doc !== null) ws.openTab({ type: "ontology", doc: entry.doc });
          else void ws.openFile(entry.path);
        }
        break;
      case "copyPaths":
        void navigator.clipboard.writeText(entries.map((e) => ws.absolute(e.path)).join("\n")).catch(report);
        break;
      case "reveal":
        if (entries[0]) void call(commands.revealInExplorer(ws.absolute(entries[0].path))).catch(report);
        break;
      case "delete":
        if (entries.length > 0) ws.dialog.replace({ type: "deleteFiles", value: entries.map((e) => e.path) });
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

  $effect(() => {
    if (!request || !loaded) return;
    const asked = request;
    onlocated?.();
    if ("doc" in asked) void locate(asked.doc).catch(report);
    else void revealFile(asked.path).catch(report);
  });

  onMount(() => {
    ws.reveal = (path) => {
      // The copied files come with the next FilesChanged; the folders are read anew first.
      void model
        .refresh()
        .then(() => revealFile(path))
        .catch(report);
    };
    // Its state is kept while it is rebuilt (another mode) and with the UI state.
    ws.treeModels.set("project", model);
    model
      .load()
      .then(async () => {
        const kept = ws.trees.project;
        if (kept) return model.restore(kept.open, kept.selected, kept.selection ?? [], kept.places ?? {});
        // The project folder shows open.
        const root = model.rows[0];
        if (root) return model.expand(root);
      })
      .catch(report)
      // Shown as far as it came: Locate and the refreshes work from here on also after an error.
      .finally(() => (loaded = true));
    let timer: ReturnType<typeof setTimeout> | null = null;
    // Which documents there are, which is current and which can be changed: the markers follow the model.
    const stopModel = ws.subscribe((event) => {
      const relevant =
        event.documents_added.length > 0 ||
        event.documents_removed.length > 0 ||
        event.documents_moved.length > 0 ||
        event.current_ontology;
      if (!relevant) return;
      if (timer) clearTimeout(timer);
      timer = setTimeout(() => model.refresh().catch(report), 150);
    });
    const stopFiles = ws.onFiles((folders) => {
      filesChanged++;
      const changed = new Set(folders);
      void model
        .refreshLevels((item) => (item.type === "root" ? changed.has("") : item.type === "file" && changed.has(item.entry.path)))
        .then(() => (model.filtered ? model.filter(model.filtered.text) : undefined))
        .catch(report);
    });
    return () => {
      ws.trees.project = model.snapshot();
      ws.treeModels.delete("project");
      model.dispose();
      locating.end();
      ws.reveal = null;
      stopModel();
      stopFiles();
      if (timer) clearTimeout(timer);
    };
  });

  /** The tree, which takes the focus of the window. */
  let treeView: { element(): HTMLElement | undefined } | undefined = $state();
</script>

<ToolWindow id="project" title="Project" {layout} filterable focus={() => treeView?.element()} {found} query={model.filtered?.text ?? ""} onfilter={(text) => void model.filter(text).catch(report)}>
  {#snippet tools()}
    <!-- „+“: what to make, in the selected folder. -->
    <button
      type="button"
      class="ib sm"
      aria-label="New…"
      title="New…"
      aria-haspopup="menu"
      disabled={ws.project === null || ws.project.has_settings === false}
      onclick={(e) => {
        const at = e.currentTarget;
        menu = { entries: newFileMenu(newFile), ...menuAt(null, at), label: "New" };
      }}>{@html icons.plus}</button
    >
    <button
      type="button"
      class="ib sm"
      aria-label="Locate Current File"
      title="Locate Current File"
      disabled={!locatable}
      onclick={() => void locate().catch(report)}>{@html icons.locate}</button
    >
    <button type="button" class="ib sm" aria-label="Collapse All" title="Collapse All" onclick={() => model.collapseAll()}
      >{@html icons.collapseAll}</button
    >
  {/snippet}
  <TreeView
    bind:this={treeView}
    {model}
    label="Project"
    onactivate={activate}
    onselect={(row) => {
      const shown = opened(row);
      if (shown?.target.type === "file") void ws.selectFile(shown.target.path);
      else if (shown) ws.select(shown.target, shown.title, shown.kind);
    }}
    ondragrow={(event, row) => {
      const shown = opened(row);
      if (shown) dragToEditor(event, ws, shown, othersOf(row));
    }}
    onmenu={openMenu}
    ondelete={() => {
      const entries = selectedEntries();
      if (entries.length > 0) ws.dialog.replace({ type: "deleteFiles", value: entries.map((e) => e.path) });
    }}
    onrename={(row) => {
      if (row.node?.type === "root" && ws.project?.has_settings) ws.dialog.replace({ type: "renameProject" });
    }}
    current={(item) =>
      (item.type === "external" && active?.type === "ontology" && active.doc === item.entry.doc) ||
      (item.type === "file" &&
      ((item.entry.doc !== null && active?.type === "ontology" && active.doc === item.entry.doc) ||
        (item.entry.doc === null && active?.type === "file" && active.path === item.entry.path)))}
    target={(item) =>
      ws.dropFolder !== null &&
      (item.type === "root" ? ws.dropFolder === "" : item.type === "file" && item.entry.kind === "Folder" && item.entry.path === ws.dropFolder)}
  >
    {#snippet content(item)}
      {#if item.type === "root"}
        <Avatar name={ws.projectName()} size="sm" />
        <span class="tt strong">{ws.projectName()}</span>
        <span class="tpath" title={item.root}>{item.root}</span>
      {:else if item.type === "group"}
        <span class="fi group" aria-hidden="true">{@html item.group === "web" ? icons.globe : icons.hardDrives}</span>
        <span class="tt strong">{item.group === "web" ? "Online Resources" : "External Files"}</span>
        <span class="tpath">{item.entries.length}</span>
      {:else if item.type === "external"}
        {@const e = item.entry}
        <span class="kb kb-Ontology" aria-hidden="true"></span>
        <span class="tt mono ro" data-doc-id={e.doc} title={e.iri ?? e.path}>{e.name}</span>
        <span class="tpath" title={e.path}
          >{#if item.web}{e.fetched !== null ? `Cached ${ago(e.fetched)}` : ""}{:else}{folderOf(e.path)}{#if e.via}{" "}· via {e.via}{/if}{/if}</span
        >
        {#if item.web && e.iri && e.fetched !== null}
          {@const iri = e.iri}
          <button type="button" class="ib sm" aria-label="Refresh {iri}" title="Refresh: Fetch Again from the Web"
            disabled={refreshing.includes(iri)} onclick={(event) => { event.stopPropagation(); void refreshWeb(iri); }}>{@html icons.refresh}</button>
        {/if}
        <span class="tright"><span class="lk" title="Read-Only" aria-label="Read-Only">{@html icons.lock}</span></span>
      {:else}
        {@const e = item.entry}
        {#if e.kind === "Folder"}
          <span class="fi folder" aria-hidden="true">{@html icons.folderFill}</span>
        {:else if e.kind === "Ontology"}
          <span class="kb kb-Ontology" class:off={e.doc === null} aria-hidden="true"></span>
        {:else if e.kind === "Catalog"}
          <span class="fi catalog" aria-hidden="true">{@html icons.fileTextFill}</span>
        {:else}
          <span class="fi other" aria-hidden="true">{@html icons.fileFill}</span>
        {/if}
        <span
          class="tt mono"
          class:ro={e.doc !== null && !e.editable}
          class:off={e.kind === "Ontology" && e.doc === null}
          data-doc-id={e.doc ?? undefined}
          data-file={e.path}
          data-kind={e.kind}
          title={e.kind === "Ontology" && e.doc === null ? `${e.path} (Not Loaded)` : e.path}><Hit text={model.filtered ? e.path : e.name} query={model.filtered?.text} /></span
        >
        <span class="tright">
          {#if e.doc !== null && !e.editable}<span class="lk" title="Read-Only" aria-label="Read-Only">{@html icons.lock}</span>{/if}
          {#if e.current}<span class="chip">Current</span>{/if}
        </span>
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
  .tt.strong {
    font-weight: 600;
    flex: none;
  }
  .tt.mono {
    font-family: var(--font-mono);
    font-size: var(--size-mono);
  }
  .tt.ro {
    font-style: italic;
    color: var(--text-soft);
  }
  .tt.off,
  .kb.off {
    opacity: 0.55;
  }
  .tpath {
    min-width: 0;
    color: var(--text-faint);
    font-size: var(--size-list);
    font-weight: 400;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .fi {
    display: inline-flex;
    width: 15px;
    height: 15px;
    flex: none;
    color: var(--text-muted);
  }
  .fi :global(svg) {
    width: 15px;
    height: 15px;
  }
  .fi.folder {
    color: var(--folder-fill);
  }
  .fi.group {
    color: var(--text-soft);
  }
  .fi.catalog {
    color: var(--file-catalog);
  }
  .fi.other {
    color: var(--file-other);
  }
  .tright {
    margin-left: auto;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding-left: 8px;
  }
  .lk {
    display: inline-flex;
    color: var(--text-faint);
  }
  .lk :global(svg) {
    width: 11px;
    height: 11px;
  }
  .chip {
    font-size: var(--size-badge);
    padding: 0 5px;
    border-radius: var(--radius-pill);
    background: var(--bg-add);
    color: var(--link);
  }
</style>
