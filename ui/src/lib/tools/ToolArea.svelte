<!-- Stripes, docked panes, overlays and floating tools around the editor. Native tool windows render separately. -->
<script lang="ts">
  import { focusedElement } from "../focus.svelte";
  import type { Snippet } from "svelte";
  import { onMount } from "svelte";
  import { icons } from "../icons";
  import { followPress, startDrag, THRESHOLD } from "../drag/drag.svelte";
  import Splitter from "../drag/Splitter.svelte";
  import { applyToolDrop, toolTarget, type WorkGeometry } from "./drop";
  import { afterFocus } from "./focusleft";
  import { fitted, isShare, limits, TOOLS, type Box, type Sizes, type Slot, type ToolId, type ToolLayout } from "./layout.svelte";
  import { badgeLetter } from "../kinds";
  import { t, worded } from "../i18n/i18n.svelte";

  let {
    layout,
    editor,
    tool,
  }: {
    layout: ToolLayout;
    editor: Snippet;
    /** The tool window `id` with its head and content. */
    tool: Snippet<[ToolId]>;
  } = $props();

  /** The stripe icons: Phosphor's for Entities and Project, the kind badge for the tool windows of one kind. */
  const ICONS: Record<ToolId, string> = Object.fromEntries(
    TOOLS.map((t) => [
      t.id,
      t.kind
        ? `<span class="kb kb-${t.kind}" aria-hidden="true">${badgeLetter(t.kind)}</span>`
        : t.id === "project"
          ? icons.folderSimple
          : t.id === "notifications"
            ? icons.bell
            : t.id === "problems"
              ? icons.warning
              : t.id === "language"
                ? icons.functionIcon
                : icons.treeStructure,
    ]),
  ) as Record<ToolId, string>;

  let center: HTMLDivElement | undefined = $state();
  let work: HTMLDivElement | undefined = $state();
  const room = $derived(layout.room);
  onMount(() => {
    if (!center || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(([entry]) => (layout.room = { width: entry.contentRect.width, height: entry.contentRect.height }));
    observer.observe(center);
    return () => observer.disconnect();
  });

  /** The part of a floating tool window's head that stays in view, to take hold of it. */
  const HOLD = { width: 80, height: 36 };

  /** `box` where its head can be taken hold of: the window may be smaller than when it was put there. */
  function inReach(box: Box): Box {
    if (!room) return box;
    return {
      ...box,
      x: Math.max(0, Math.min(room.width - HOLD.width, box.x)),
      y: Math.max(0, Math.min(room.height - HOLD.height, box.y)),
    };
  }

  /** Whether a press on `target` takes hold of the head of a tool window, not of a button or a field in it. */
  const onHead = (target: HTMLElement) => target.closest(".pane-h") !== null && target.closest("button, input") === null;
  /** The tool window with the keyboard focus: its stripe button alone is in the accent color. */
  const focused = $derived(((focusedElement()?.closest("[data-tool]") as HTMLElement | null)?.dataset.tool as ToolId | undefined) ?? null);

  const lt = $derived(layout.docked("lt"));
  const lb = $derived(layout.docked("lb"));
  const rt = $derived(layout.docked("rt"));
  const rb = $derived(layout.docked("rb"));
  const bl = $derived(layout.docked("bl"));
  const br = $derived(layout.docked("br"));

  /** The areas as they show: what was set, as far as the editor keeps its room. */
  const beside = $derived(layout.beside);
  const fit = $derived(fitted(layout.sizes, room, beside, layout.held));
  const sizes = $derived(fit.sizes);
  /** The most `which` can be set to now. */
  const most = (which: keyof Sizes) => (which === "left" || which === "right" || which === "bottom" ? fit.max[which] : limits(which).max);
  const undocked = $derived(
    (["lt", "lb", "rt", "rb", "bl", "br"] as Slot[]).flatMap((slot) => {
      const id = layout.undocked(slot);
      return id ? [{ id, slot }] : [];
    }),
  );

  /** Alt+n: shows `id` and gives it the focus; a shown one without the focus gets it, else it hides (IntelliJ). */
  export function toggle(id: ToolId) {
    const state = layout.tools[id];
    const element = document.querySelector<HTMLElement>(`[data-tool="${id}"]`);
    if (state.visible && element && !element.contains(document.activeElement)) {
      layout.focus(id);
      return;
    }
    press(id);
  }

  /** The stripe button: hides a shown tool window, shows a hidden one with the focus (IntelliJ). Pressing it leaves
   *  the focus where it is, so that an unpinned tool window does not hide on losing it and show again. */
  function press(id: ToolId) {
    if (layout.tools[id].visible) layout.hide(id);
    else void layout.open(id);
  }

  /** The areas a dragged tool window can land in, measured now. */
  function geometry(): WorkGeometry {
    const rect = (element: Element | null | undefined) => {
      const r = element?.getBoundingClientRect();
      return r ? { x: r.left, y: r.top, w: r.width, h: r.height } : { x: 0, y: 0, w: 0, h: 0 };
    };
    return {
      width: window.innerWidth,
      height: window.innerHeight,
      left: rect(work?.querySelector('nav[data-stripe="left"]')),
      right: rect(work?.querySelector('nav[data-stripe="right"]')),
      center: rect(center),
      buttons: [...(work?.querySelectorAll<HTMLElement>("nav.stripe [data-tool-button]") ?? [])].map((b) => ({
        id: b.dataset.toolButton as ToolId,
        rect: rect(b),
      })),
    };
  }

  /** Dragging tool window `id` by its stripe button or its head. */
  function dragTool(event: PointerEvent, id: ToolId) {
    const tool = TOOLS.find((t) => t.id === id);
    const title = tool ? worded(tool.title) : id;
    startDrag(
      event,
      tool?.kind ? { title, icon: badgeLetter(tool.kind), badge: `kb-${tool.kind}` } : { title, icon: ICONS[id] },
      (point) => toolTarget(point, geometry(), layout, id),
      (target) => applyToolDrop(layout, id, target.value),
    );
  }

  /** A double click on the head of a tool window makes it as large as it gets, or gives it back its size. */
  function toggleSize(event: MouseEvent) {
    const target = event.target as HTMLElement;
    if (!onHead(target) || target.closest("a, select, textarea, [role=button], [role=tab]")) return;
    const id = target.closest<HTMLElement>("[data-tool]")?.dataset.tool as ToolId | undefined;
    if (id && layout.tools[id]) layout.toggleSize(id);
  }

  /** A press on the head of a docked or undocked tool window may become a drag; a floating one
   *  moves by its head instead (`floatDrag`). */
  function head(event: PointerEvent) {
    const target = event.target as HTMLElement;
    if (!onHead(target)) return;
    const id = target.closest<HTMLElement>("[data-tool]")?.dataset.tool as ToolId | undefined;
    if (!id || !layout.tools[id] || layout.tools[id].mode === "float") return;
    dragTool(event, id);
  }

  /** Takes hold of the divider `splitter` that sets `which`: its way in px to the right or down makes it bigger
   *  (`sign` 1) or smaller. */
  function size(which: keyof Sizes, sign: 1 | -1, splitter: HTMLElement): (px: number) => void {
    const from = sizes[which];
    // A split is a share of the side column or of the bottom row.
    const parent = splitter.parentElement as HTMLElement;
    const whole = !isShare(which) ? 1 : Math.max(1, which === "bottomSplit" ? parent.clientWidth : parent.clientHeight);
    return (px) => layout.resize(which, from + (px * sign) / whole, { room, beside });
  }

  /** Moving a floating tool window by its head, resizing it by its corner. It stays put until the pointer moved far
   *  enough for a drag: a double click must not move it. */
  function floatDrag(event: PointerEvent, id: ToolId, resize: boolean) {
    const target = event.target as HTMLElement;
    if (!resize && !onHead(target)) return;
    const stored = layout.floats[id];
    if (!stored) return;
    const box = inReach(stored);
    if (event.button !== 0) return;
    event.preventDefault();
    const { clientX, clientY } = event;
    let moves = false;
    followPress(event, (e) => {
      const [dx, dy] = [e.clientX - clientX, e.clientY - clientY];
      moves ||= Math.hypot(dx, dy) >= THRESHOLD;
      if (!moves) return;
      layout.setFloat(
        id,
        resize ? { ...box, w: Math.max(220, box.w + dx), h: Math.max(160, box.h + dy) } : inReach({ ...box, x: box.x + dx, y: box.y + dy }),
      );
    });
  }
</script>

{#snippet stripe(side: "left" | "right")}
  {@const entries = layout.stripe(side)}
  <nav class="stripe" data-stripe={side} style:grid-template-rows={entries.map(({ kind }) => `var(--row-${kind})`).join(" ")} aria-label={side === "left" ? t("tools-left") : t("tools-right")}>
    {#each entries as entry, i (i)}
      {#if entry.kind === "separator"}
        <span class="ssep"></span>
      {:else if entry.kind === "space"}
        <span></span>
      {:else}
        <button
          type="button"
          class="ib"
          class:on={entry.on}
          class:focus={entry.on && focused === entry.id}
          aria-pressed={entry.on}
          data-tool-button={entry.id}
          aria-label={entry.title}
          title={entry.title}
          onmousedown={(e) => e.preventDefault()}
          onpointerdown={(e) => dragTool(e, entry.id)}
          onclick={() => void press(entry.id)}>{@html ICONS[entry.id]}</button
        >
      {/if}
    {/each}
  </nav>
{/snippet}

{#snippet divider(which: keyof Sizes, axis: "x" | "y", sign: 1 | -1, name: string, tools: (ToolId | null)[])}
  {@const min = limits(which).min}
  {@const max = most(which)}
  {@const unit = isShare(which) ? 100 : 1}
  <Splitter
    {axis}
    label={isShare(which) ? t("resize-split", { name }) : t("resize-area", { name })}
    title={t("drag-to-resize")}
    value={sizes[which] * unit}
    min={min * unit}
    max={Number.isFinite(max) ? max * unit : undefined}
    begin={(splitter) => size(which, sign, splitter)}
    reset={() => layout.resetSize(which, { room, beside })}
    divides={tools.filter((id) => id !== null).join(" ")}
    onfocusout={() => tools.forEach((id) => id && afterFocus(id, layout))}
  />
{/snippet}

<div class="work" bind:this={work}>
  {@render stripe("left")}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="center" bind:this={center} onpointerdown={head} ondblclick={toggleSize}>
    <div class="upper">
      {#if lt || lb}
        <div class="side" style:width="{sizes.left}px">
          {#if lt}<div class="slot" style:flex={lb ? sizes.leftSplit : 1}>{@render tool(lt)}</div>{/if}
          {#if lt && lb}
            {@render divider("leftSplit", "y", 1, t("tools-left"), [lt, lb])}
          {/if}
          {#if lb}<div class="slot" style:flex={lt ? 1 - sizes.leftSplit : 1}>{@render tool(lb)}</div>{/if}
        </div>
        {@render divider("left", "x", 1, t("tools-left"), [lt, lb])}
      {/if}
      <div class="ed">{@render editor()}</div>
      {#if rt || rb}
        {@render divider("right", "x", -1, t("tools-right"), [rt, rb])}
        <div class="side" style:width="{sizes.right}px">
          {#if rt}<div class="slot" style:flex={rb ? sizes.rightSplit : 1}>{@render tool(rt)}</div>{/if}
          {#if rt && rb}
            {@render divider("rightSplit", "y", 1, t("tools-right"), [rt, rb])}
          {/if}
          {#if rb}<div class="slot" style:flex={rt ? 1 - sizes.rightSplit : 1}>{@render tool(rb)}</div>{/if}
        </div>
      {/if}
    </div>
    {#if bl || br}
      {@render divider("bottom", "y", -1, t("tools-bottom"), [bl, br])}
      <div class="lower" style:height="{sizes.bottom}px">
        {#if bl}<div class="slot" style:flex={br ? sizes.bottomSplit : 1}>{@render tool(bl)}</div>{/if}
        {#if bl && br}
          {@render divider("bottomSplit", "x", 1, t("tools-bottom"), [bl, br])}
        {/if}
        {#if br}<div class="slot" style:flex={bl ? 1 - sizes.bottomSplit : 1}>{@render tool(br)}</div>{/if}
      </div>
    {/if}
    {#each undocked as { id, slot } (id)}
      <div
        class="overlay {slot}"
        style:width={slot.startsWith("b") ? null : `${slot.startsWith("l") ? sizes.left : sizes.right}px`}
        style:height={slot.startsWith("b") ? `${sizes.bottom}px` : null}
      >
        {@render tool(id)}
      </div>
    {/each}
    {#each layout.floating() as id (id)}
      {@const stored = layout.floats[id]}
      {#if stored}
        {@const box = inReach(stored)}
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div
          class="float"
          style:left="{box.x}px"
          style:top="{box.y}px"
          style:width="{box.w}px"
          style:height="{box.h}px"
          onpointerdown={(e) => floatDrag(e, id, false)}
        >
          {@render tool(id)}
          <div class="grip" aria-hidden="true" onpointerdown={(e) => floatDrag(e, id, true)}></div>
        </div>
      {/if}
    {/each}
  </div>
  {@render stripe("right")}
</div>

<style>
  .work {
    flex: 1;
    min-height: 0;
    display: flex;
    overflow: hidden;
  }
  /* The rows by what stands in them, each with the distance to the next: where the height does not reach, the distances
     go first, then the buttons get lower. */
  .stripe {
    --row-button: minmax(24px, 36px);
    --row-separator: minmax(5px, 11px);
    --row-space: minmax(0, 1fr);
    width: 40px;
    flex: none;
    display: grid;
    align-items: start;
    justify-items: center;
    padding-top: 2px;
  }
  .stripe .ib {
    width: 30px;
    height: min(30px, 100%);
    border-radius: var(--radius-control);
  }
  .stripe .ib :global(svg) {
    width: 17px;
    height: 17px;
  }
  .ssep {
    width: 20px;
    height: 1px;
    background: var(--separator);
    margin: 2px 0;
  }
  .center {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
    position: relative;
  }
  .upper {
    flex: 1;
    min-height: 0;
    display: flex;
  }
  .side {
    flex: none;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .slot {
    min-height: 0;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .slot > :global(*) {
    flex: 1;
    min-height: 0;
  }
  .ed {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .lower {
    flex: none;
    display: flex;
    min-height: 0;
  }
  .overlay {
    position: absolute;
    z-index: var(--z-float);
    display: flex;
    flex-direction: column;
    border-radius: var(--radius-island);
    box-shadow: var(--shadow-dialog);
    border: 1px solid var(--border-popup);
  }
  .overlay > :global(*) {
    flex: 1;
    min-height: 0;
  }
  .overlay.lt,
  .overlay.lb {
    left: 0;
    top: 0;
    bottom: 0;
  }
  .overlay.rt,
  .overlay.rb {
    right: 0;
    top: 0;
    bottom: 0;
  }
  .overlay.bl,
  .overlay.br {
    left: 0;
    right: 0;
    bottom: 0;
  }
  .float {
    position: absolute;
    z-index: calc(var(--z-float) + 5);
    display: flex;
    flex-direction: column;
    border-radius: var(--radius-island);
    box-shadow: var(--shadow-dialog);
    border: 1px solid var(--border-popup);
  }
  .float > :global(section) {
    flex: 1;
    min-height: 0;
  }
  .float :global(.pane-h) {
    cursor: move;
  }
  .grip {
    position: absolute;
    right: 0;
    bottom: 0;
    width: 14px;
    height: 14px;
    cursor: nwse-resize;
  }
</style>
