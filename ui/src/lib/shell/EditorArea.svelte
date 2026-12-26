<!--
  Editor split tree, tab bodies and drag routing. Local tab/row drops use measured group geometry; remote tabs
  arrive through native events with unsaved text seeded before mounting their editor. Focus mode renders one
  surface without tab bars. Group state belongs to Workspace; this component owns DOM measurements/listeners.
-->
<script lang="ts">
  import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
  import { onMount, tick } from "svelte";
  import { commands, events, type TabDropAnswer, type TabDropEvent, type ScreenPoint } from "../api/bindings";
  import { call } from "../api/core";
  import { dragging, followPress, startDrag, type Point } from "../drag/drag.svelte";
  import { find } from "../actions/edit";
  import { actionKey } from "../actions/menus";
  import { reopenClosedTab } from "../actions/tab";
  import { toolAction } from "../actions/view";
  import { icons } from "../icons";
  import SourceEditor from "../source/SourceEditor.svelte";
  import TextEditor from "../text/TextEditor.svelte";
  import { badgeLetter } from "../kinds";
  import ViewTab from "../view/ViewTab.svelte";
  import FocusBar from "./FocusBar.svelte";
  import type { EditorNode } from "./groups.svelte";
  import { EDGE, FOREIGN_WIDTH, motion, TAB_GAP } from "./tabbar";
  import TabBar from "./TabBar.svelte";
  import { tabTarget, type GroupGeometry, type TabDrop } from "./tabdrop";
  import { fromScreen, tabOf } from "./transfer";
  import type { Tab, Workspace } from "./workspace.svelte";
  import { msg, t } from "../i18n/i18n.svelte";

  let { ws }: { ws: Workspace } = $props();

  /** The tab id a tab from another window has while it is dragged over this one. */
  const FOREIGN = "\u0000foreign";
  /** Where the picture of a dragged tab is, from the pointer (`DragLayer`). */
  const GHOST = { x: 14, y: 10 };

  let area: HTMLDivElement | undefined = $state();
  /** The tab dragged in this window and its width. */
  let drag: { id: string; width: number } | null = $state(null);
  /** A drop just placed the tabs: they do not animate (they glide from the picture instead). */
  let quiet = $state(false);

  /** The gap in group `id`'s bar while a tab is dragged over it, with a picture of the tab; a tab from another
   *  window or a row of a tool window gets a width of ours. */
  function gapIn(id: string) {
    const value = dragging.target?.value as TabDrop | undefined;
    const item = dragging.item;
    if (value?.type !== "move" || !value.bar || value.group !== id || !item) return null;
    return { index: value.index, width: drag?.width ?? FOREIGN_WIDTH, title: item.title, letter: item.icon, badge: item.badge };
  }

  function rect(element: Element | null | undefined) {
    const r = element?.getBoundingClientRect();
    return r ? { x: r.left, y: r.top, w: r.width, h: r.height } : { x: 0, y: 0, w: 0, h: 0 };
  }

  /** The groups as they show now; the tab `without` (dragged) is not counted. */
  function geometry(without: string | null = null): GroupGeometry[] {
    return [...(area?.querySelectorAll<HTMLElement>("[data-group]") ?? [])].map((island) => {
      const strip = island.querySelector<HTMLElement>(".tstrip");
      const cells = [...island.querySelectorAll<HTMLElement>(".tstrip > .etab")].filter((c) => c.dataset.tab !== without);
      return {
        id: island.dataset.group ?? "",
        whole: rect(island),
        bar: rect(island.querySelector(".etabs")),
        strip: rect(strip),
        widths: cells.map((c) => c.offsetWidth),
        scroll: strip?.scrollLeft ?? 0,
        content: rect(island.querySelector(".content")),
      };
    });
  }

  /** The cell of tab `id` in the bars. */
  function cellOf(id: string): HTMLElement | undefined {
    return [...(area?.querySelectorAll<HTMLElement>(".tstrip > .etab") ?? [])].find((c) => c.dataset.tab === id);
  }

  /** Near an end of a strip, a dragged tab scrolls it. */
  function edgeScroll(point: Point) {
    for (const strip of area?.querySelectorAll<HTMLElement>(".tstrip") ?? []) {
      const r = strip.getBoundingClientRect();
      if (point.y < r.top || point.y >= r.bottom || point.x < r.left || point.x >= r.right) continue;
      if (point.x < r.left + EDGE) strip.scrollLeft -= 8;
      else if (point.x >= r.right - EDGE) strip.scrollLeft += 8;
    }
  }

  /** The tab `id` glides from the picture of the pointer at `from` (window coordinates) to its place. */
  function glideFrom(id: string, from: { x: number; y: number }) {
    const duration = motion();
    const element = cellOf(id);
    if (!element || duration === 0) return;
    const r = element.getBoundingClientRect();
    const dx = from.x + GHOST.x - r.left;
    const dy = from.y + GHOST.y - r.top;
    element.animate([{ transform: `translate(${dx}px, ${dy}px)` }, { transform: "none" }], { duration, easing: "ease-out" });
  }

  const screen = (x: number, y: number): ScreenPoint => ({ x: Math.round(x), y: Math.round(y) });

  /** The picture of a dragged tab: its kind badge, the file icon for a text tab. */
  function dragItem(title: string, kind: string) {
    return kind === "File" ? { title, icon: icons.fileText } : { title, icon: badgeLetter(kind as never), badge: `kb-${kind}` };
  }

  function dragTab(event: PointerEvent, id: string) {
    const tab = ws.tab(id);
    if (!tab) return;
    /** The other window of the project under the pointer, as the app said last, and the one being asked. */
    let remote: string | null = null;
    let asking = false;
    /** The tab collapsing at its place, from the first move of the drag on. */
    let collapse: Animation | null = null;
    let last: Point | null = null;
    /** Until the drag ends: a window found later is no target any more. */
    let live = true;
    const over = (label: string | null, point: Point | null) => {
      if (remote !== null && remote !== label) void commands.dragOver(remote, null).catch(() => {});
      remote = label;
      if (label !== null && point !== null) {
        void commands.dragOver(label, { title: tab.title, kind: tab.kind, at: screen(point.screenX, point.screenY) }).catch(() => {});
      }
    };
    const begin = () => {
      const element = cellOf(id);
      const width = element?.offsetWidth ?? FOREIGN_WIDTH;
      drag = { id, width };
      const duration = motion();
      if (element && duration > 0) {
        collapse = element.animate(
          [
            { width: `${width}px`, marginRight: `${TAB_GAP}px` },
            { width: "0px", marginRight: "0px" },
          ],
          { duration, easing: "ease-out", fill: "forwards" },
        );
      }
    };
    const find = (point: Point) => {
      if (drag === null) begin();
      last = point;
      edgeScroll(point);
      const size = { width: window.innerWidth, height: window.innerHeight };
      const target = tabTarget(point, geometry(id), ws.editors, id, size);
      if (target?.value.type !== "window") {
        if (remote !== null) over(null, null);
        return target;
      }
      if (!asking) {
        asking = true;
        void commands
          .windowAt(screen(point.screenX, point.screenY))
          .then((label) => {
            if (live) over(label, label === null ? null : point);
          })
          .catch(() => {})
          .finally(() => (asking = false));
      } else if (remote !== null) {
        over(remote, point);
      }
      if (remote === null) return target;
      return { value: { type: "remote", label: remote, x: point.screenX, y: point.screenY } as TabDrop, label: t("drop-move-to-window"), preview: null };
    };
    // It stays here (Esc, nowhere to go, or the other window did not take it): it opens again at its place and
    // glides back there.
    const reopen = () => {
      const running = collapse;
      collapse = null;
      if (running) {
        running.reverse();
        running.onfinish = () => running.cancel();
      }
      if (last) glideFrom(id, last);
    };
    const drop = (value: TabDrop) => {
      if (value.type === "remote" || value.type === "window") {
        const moving = value.type === "remote"
          ? ws.transfer(tab, (sent) => call(commands.dropTab(value.label, sent, screen(value.x, value.y))))
          : ws.detach(tab, screen(value.x - 80, value.y - 20));
        void moving.then((stays) => {
          if (stays) reopen();
        });
      } else {
        ws.dropTabHere(id, value, () => {
          quiet = true;
          collapse?.cancel();
          const from = last;
          void tick().then(() => {
            if (from && value.type === "move") glideFrom(id, from);
            requestAnimationFrame(() => (quiet = false));
          });
        }, reopen);
      }
    };
    startDrag(
      event,
      dragItem(tab.title, tab.kind),
      find,
      (target) => drop(target.value),
      dragging,
      (dropped) => {
        live = false;
        // A remote preview goes with the drag, dropped or not; the drop event follows it.
        if (remote !== null) void commands.dragOver(remote, null).catch(() => {});
        const was = drag !== null;
        drag = null;
        if (was && !dropped) reopen();
      },
    );
  }

  /** The group a drop on the surface of the focus mode names: none. */
  const FOCUS_GROUP = "\u0000focus";

  /** The id a row of a tool window has while it is dragged: in no group. */
  const ROW = "\u0000row";

  // Rows of the tool windows dragged here open where they are released.
  onMount(() => {
    ws.editorDrop = {
      find: (point) => {
        if (ws.focusMode) {
          // One surface: what is dropped anywhere on it shows there.
          const whole = rect(area);
          const over = point.x >= whole.x && point.x < whole.x + whole.w && point.y >= whole.y && point.y < whole.y + whole.h;
          return over ? { value: { type: "move", group: FOCUS_GROUP, index: 0 } as TabDrop, label: t("drop-open-here"), preview: whole } : null;
        }
        edgeScroll(point);
        const target = tabTarget(point, geometry(), ws.editors, ROW, { width: window.innerWidth, height: window.innerHeight }, false);
        return target?.value.type === "move" && !target.value.bar ? { ...target, label: t("drop-open-here") } : target;
      },
      drop: (value, rows) => {
        quiet = true;
        void tick().then(() => requestAnimationFrame(() => (quiet = false)));
        if (ws.focusMode) {
          for (const row of rows) ws.openTab(row.target, row.title, row.kind);
          return;
        }
        if (value.type !== "move" && value.type !== "split") return;
        ws.openDroppedRows(rows, value);
      },
    };
    return () => {
      ws.editorDrop = null;
    };
  });

  /** Where a tab from another window would land at the screen point `at`. */
  function foreignTarget(at: ScreenPoint) {
    const p = fromScreen(at);
    const point = { ...p, screenX: at.x, screenY: at.y };
    return tabTarget(point, geometry(), ws.editors, FOREIGN, { width: window.innerWidth, height: window.innerHeight }, false);
  }

  // A tab of another window of the project over this one: the same preview as for our own.
  onMount(() => {
    const window = getCurrentWebviewWindow();
    const dragged = events.tabDragEvent(window).listen(({ payload }) => {
      if (payload === null) {
        dragging.item = null;
        dragging.target = null;
        return;
      }
      const p = fromScreen(payload.at);
      dragging.item = dragItem(payload.title, payload.kind);
      dragging.x = p.x;
      dragging.y = p.y;
      dragging.target = foreignTarget(payload.at);
    });
    const dropped = events.tabDropEvent(window).listen(({ payload }) => {
      void receiveDrop(payload);
    });
    return () => {
      void dragged.then((stop) => stop()).catch(() => {});
      void dropped.then((stop) => stop()).catch(() => {});
    };
  });

  async function receiveDrop(payload: TabDropEvent) {
    dragging.item = null;
    dragging.target = null;
    const session = ws.session;
    const active = () => session.alive && ws.session === session;
    try {
      const started = performance.now();
      const remaining = await commands.claimTabDrop(payload.id);
      if (remaining === null) return;
      let answer: TabDropAnswer = "Unavailable";
      let title = "";
      try {
        // Using the time since sending the claim also covers delayed delivery of the grant.
        if (performance.now() - started >= remaining || !active() || ws.opening || session.project === null) return;
        const opened = tabOf(payload.tab);
        const target = opened.target;
        if (target.type === "ontology" && !ws.infos().some((doc) => doc.id === target.doc)) return;
        if (!ws.canReceive(opened)) {
          answer = "ConflictingText";
          return;
        }
        const value = foreignTarget(payload.at)?.value;
        quiet = true;
        void tick().then(() => requestAnimationFrame(() => (quiet = false)));
        let id: string | null;
        if (value?.type === "move" || value?.type === "split") {
          id = ws.openAt(opened.target, ws.incomingPlace(value), opened.title, opened.kind, opened.mode);
        } else if (ws.focusMode) {
          const group = ws.editors.group(ws.editors.focused) ?? ws.editors.groups[0];
          id = ws.openAt(opened.target, { group: group.id, index: group.tabs.length }, opened.title, opened.kind, opened.mode);
        } else {
          ws.openTab(opened.target, opened.title, opened.kind);
          id = ws.active;
          const tab = ws.tab(id);
          if (tab) tab.mode = opened.mode;
        }
        if (id === null) return;
        // The text comes only with a tab that shows it; checked above in this same synchronous step.
        ws.received(opened);
        ws.receivedView(id, opened.view);
        title = ws.tab(id)?.title ?? opened.title ?? "";
        // Accepting also counts the draft as unsaved here natively, before the origin lets go of it.
        answer = "Accepted";
      } finally {
        const delivered = await commands.answerTabDrop(payload.id, answer);
        // Too late for the origin, which keeps its tab: nothing is lost, the tab is in both windows.
        if (answer === "Accepted" && !delivered && active()) {
          ws.notify({ kind: "warning", text: msg("notify-also-stays", { name: title }) });
        }
      }
    } catch (error) {
      if (active()) ws.report(error);
    }
  }

  /** Dragging the divider of the split at `path`. */
  function divide(event: PointerEvent, path: ("a" | "b")[], dir: "row" | "column", share: number) {
    if (event.button !== 0) return;
    event.preventDefault();
    const handle = event.currentTarget as HTMLElement;
    const parent = handle.parentElement;
    if (!parent) return;
    const total = dir === "row" ? parent.clientWidth : parent.clientHeight;
    const start = dir === "row" ? event.clientX : event.clientY;
    followPress(event, (e) => ws.editors.resize(path, share + ((dir === "row" ? e.clientX : e.clientY) - start) / Math.max(1, total)));
  }
</script>

{#snippet node(n: EditorNode, path: ("a" | "b")[])}
  {#if n.type === "split"}
    <div class="split {n.dir}">
      <div class="part" style:flex="{n.share} 1 0">{@render node(n.a, [...path, "a"])}</div>
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div
        class="div {n.dir}"
        aria-hidden="true"
        title={t("drag-to-resize")}
        onpointerdown={(e) => divide(e, path, n.dir, n.share)}
        ondblclick={() => ws.editors.resize(path, 0.5)}
      ></div>
      <div class="part" style:flex="{1 - n.share} 1 0">{@render node(n.b, [...path, "b"])}</div>
    </div>
  {:else}
    {@const group = ws.editors.group(n.id)}
    {#if group}
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
      <main
        class="island"
        data-group={group.id}
        onpointerdowncapture={() => ws.editors.focus(group.id)}
      >
        {#if group.tabs.length === 0}
          <!-- An empty group: no bar, hints in the middle; a double click maximizes. -->
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div class="content empty" ondblclick={() => ws.shell?.toggleMaximized()}>
            {@render hints()}
          </div>
        {:else}
          <TabBar {ws} {group} gap={gapIn(group.id)} dragged={drag?.id ?? null} {quiet} ondragtab={dragTab} />
        {/if}
        <div class="content" hidden={group.tabs.length === 0} data-popup-bounds>
          {#each group.tabs as id (id)}
            {@const tab = ws.tab(id)}
            {#if tab}
              <div class="pane" hidden={id !== group.active}>{@render body(tab)}</div>
            {/if}
          {/each}
        </div>
      </main>
    {/if}
  {/if}
{/snippet}

{#snippet body(tab: Tab)}
  {#if tab.target.type === "file"}
    <!-- A text tab: one view only. -->
    <div class="mode"><TextEditor {ws} {tab} /></div>
  {:else}
    <div class="mode" hidden={tab.mode !== "editor"}><ViewTab {ws} {tab} /></div>
    <!-- Holding text the core did not take, the source stays while the editor shows: switching keeps it. -->
    {#if tab.mode === "source" || tab.untaken || tab.sourceBusy}
      {#key tab.sourceMount}
        <div class="mode" hidden={tab.mode !== "source"}><SourceEditor {ws} {tab} /></div>
      {/key}
    {/if}
  {/if}
{/snippet}

{#snippet hints()}
  <dl class="hints">
    {#if ws.shell}
      <dt>{t("tool-entities")}</dt>
      <dd><kbd>{actionKey(toolAction("entities"))}</kbd></dd>
      <dt>{t("tool-project")}</dt>
      <dd><kbd>{actionKey(toolAction("project"))}</kbd></dd>
      <dt>{t("empty-filter")}</dt>
      <dd><kbd>{actionKey(find)}</kbd></dd>
    {/if}
    {#if !ws.focusMode}
      <dt>{t("action-reopen-tab")}</dt>
      <dd><kbd>{actionKey(reopenClosedTab)}</kbd></dd>
    {/if}
  </dl>
  <p class="drop">{t("empty-drag")}</p>
{/snippet}

<div class="area" bind:this={area}>
  {#if ws.focusMode}
    {@const tab = ws.focusTab}
    <main class="island" data-focus-surface>
      <FocusBar {ws} />
      {#if tab}
        <div class="content" data-popup-bounds>{@render body(tab)}</div>
      {:else}
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div class="content empty" ondblclick={() => ws.shell?.toggleMaximized()}>{@render hints()}</div>
      {/if}
    </main>
  {:else}
    {@render node(ws.editors.root, [])}
  {/if}
</div>

<style>
  .area,
  .part,
  .split {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
  }
  .split.row {
    flex-direction: row;
  }
  .split.column {
    flex-direction: column;
  }
  .part {
    flex-direction: column;
  }
  /* The 6 px gap between the islands is the divider; only the pointer changes on it. */
  .div {
    flex: none;
  }
  .div.row {
    width: 6px;
    cursor: col-resize;
  }
  .div.column {
    height: 6px;
    cursor: row-resize;
  }
  .island {
    position: relative;
    flex: 1;
    min-width: 0;
    min-height: 0;
    background: var(--bg-editor);
    border-radius: var(--radius-island);
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }
  /* In the focus mode its bar lies over the top right of the content: what floats above the content keeps clear of
     it. */
  [data-focus-surface] {
    --float-right: 110px;
  }
  .content {
    flex: 1;
    min-height: 0;
    position: relative;
  }
  .pane,
  .mode {
    height: 100%;
  }
  .empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 18px;
    color: var(--text-muted);
    user-select: none;
  }
  .hints {
    display: grid;
    grid-template-columns: auto auto;
    gap: 10px 18px;
    margin: 0;
  }
  .hints dt {
    text-align: right;
  }
  .hints dd {
    margin: 0;
  }
  kbd {
    font-family: var(--font-ui);
    font-size: var(--size-small);
    color: var(--link);
  }
  .drop {
    margin: 0;
    color: var(--text-faint);
  }
  [hidden] {
    display: none !important;
  }
</style>
