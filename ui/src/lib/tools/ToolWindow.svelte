<!--
  Shared tool chrome: layout actions, responsive tabs/filter and content bounds.
  Focus leaving the pane delegates dismissal to the layout; menu focus and application deactivation are exempt.
-->
<script lang="ts">
  import { onDestroy, tick, untrack, type Snippet } from "svelte";
  import type { Place } from "../actions/context";
  import { find as findAction } from "../actions/edit";
  import { actionFor } from "../actions/keymap";
  import { enterPlace, leavePlace } from "../actions/place.svelte";
  import { icons } from "../icons";
  import type { MenuEntry } from "../shell/menu";
  import FilterChip from "../shell/FilterChip.svelte";
  import Popup from "../shell/Popup.svelte";
  import { MODES, SLOTS, type ToolId, type ToolLayout } from "./layout.svelte";

  /** A filter in force: what it shows, the menu that changes it, × to clear it (none without `onclear`). */
  type Filtered = { label: string; detail?: string; title: string; entries?: MenuEntry[]; onclear?: (() => void) | null };

  /** What in the content takes the focus (its tree, its list): from the filter with ↓ and Esc, and when the window
   *  is opened. A window with a filter must name it. */
  type Focus = () => HTMLElement | null | undefined;
  type Filtering = { filterable: true; focus: Focus } | { filterable?: false; focus?: Focus };

  let {
    id,
    title,
    layout,
    count = null,
    found = "",
    filterable = false,
    focus,
    onfilter,
    query = "",
    menuTop = [],
    filtered = null,
    filterBar,
    bar,
    tools,
    children,
  }: Filtering & {
    id: ToolId;
    title: string;
    layout: ToolLayout;
    count?: number | null;
    /** „n found“ while filtering. */
    found?: string;
    /** The filter text changed; empty when the filter closes. */
    onfilter?: (text: string) => void;
    /** The filter the content applies now; when it is cleared from elsewhere (Locate), the field empties too. */
    query?: string;
    /** Entries of the tool window itself, above the layout entries of the ⋮ menu (e.g. the filter of the taxonomy). */
    menuTop?: MenuEntry[];
    /** What filters of the tool window leave out: a sign in its head each, with × to show everything; `entries` of
     *  its own, else the window's menu. */
    filtered?: Filtered | Filtered[] | null;
    /** Settings of what the window shows that are always there: before the signs. */
    filterBar?: Snippet;
    /** Tabs of the content (FramedTab) and what belongs to them: in the head beside the title when there is room,
     *  else a line of their own beneath it, standing on its line as the editor tabs do. */
    bar?: Snippet;
    tools?: Snippet;
    children: Snippet;
  } = $props();

  let section: HTMLElement | undefined = $state();
  /** The width of the window: wide enough, the filter chip and the search field stand in the head beside the title
   *  instead of a line of their own (as for a Problems window docked at the bottom). */
  let width = $state(0);
  const WIDE = 560;
  const wide = $derived(width >= WIDE);
  /** Wide enough for the tabs in the head too. */
  const BAR_WIDE = 900;
  const barInHead = $derived(bar !== undefined && width >= BAR_WIDE);
  $effect(() => {
    if (!section) return;
    width = section.clientWidth;
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => (width = section?.clientWidth ?? 0));
    observer.observe(section);
    return () => observer.disconnect();
  });
  let filtering = $state(false);
  const chips = $derived(filtered === null ? [] : Array.isArray(filtered) ? filtered : [filtered]);
  /** Whether the filter line has something to show. */
  const finding = $derived(filtering || chips.length > 0 || filterBar !== undefined);
  let text = $state("");
  let input: HTMLInputElement | undefined = $state();
  $effect(() => {
    if (query === "") untrack(() => (text = ""));
  });
  $effect(() => {
    if (!focus) return;
    const target = focus;
    layout.focusTargets.set(id, target);
    return () => {
      if (layout.focusTargets.get(id) === target) layout.focusTargets.delete(id);
    };
  });

  const placed = $derived(layout.tools[id]);
  const menu: MenuEntry[] = $derived([
    ...(menuTop.length > 0 ? [...menuTop, { kind: "separator" } as MenuEntry] : []),
    { kind: "heading", label: "View Mode" },
    ...MODES.map(([mode, label]): MenuEntry => ({
      kind: "item",
      label,
      checked: placed.mode === mode ? "●" : "",
      run: () => layout.setMode(id, mode),
    })),
    { kind: "separator" },
    { kind: "heading", label: "Move To" },
    ...SLOTS.map(([slot, label]): MenuEntry => ({
      kind: "item",
      label,
      checked: placed.slot === slot && placed.mode !== "float" && placed.mode !== "window" ? "●" : "",
      run: () => layout.moveTo(id, slot),
    })),
    { kind: "separator" },
    { kind: "item", label: "Hide", shortcut: "Shift+Esc", run: () => layout.hide(id) },
  ]);

  async function openFilter() {
    filtering = true;
    await tick();
    input?.focus();
    input?.select();
  }

  function closeFilter() {
    filtering = false;
    text = "";
    onfilter?.("");
    focus?.()?.focus();
  }

  /** Edit › Find… (Ctrl+F) opens its filter while it had the focus last. */
  const place: Place = {
    get find() {
      return filterable ? () => void openFilter() : undefined;
    },
  };
  onDestroy(() => leavePlace(place));

  function onkeydown(event: KeyboardEvent) {
    if (event.key === "Escape" && event.shiftKey) {
      event.preventDefault();
      layout.hide(id);
    }
  }

  function filterKey(event: KeyboardEvent) {
    // Find… leaves its key to text fields; in the filter field it selects what is typed.
    if (actionFor(event, "app", [findAction]) !== undefined) {
      event.preventDefault();
      input?.select();
    } else if (event.key === "Escape" && !event.shiftKey) {
      event.preventDefault();
      event.stopPropagation();
      closeFilter();
    } else if (event.key === "ArrowDown") {
      event.preventDefault();
      focus?.()?.focus();
    }
  }

  /** The focus left: unless it went to a menu of the window or to another application. */
  function onfocusout() {
    setTimeout(() => {
      if (!document.hasFocus()) return;
      const active = document.activeElement;
      if (active && (section?.contains(active) || active.closest(".menu-pop"))) return;
      layout.focusLeft(id);
    }, 0);
  }
</script>

{#snippet finder()}
      {@render filterBar?.()}
      {#each chips as chip (chip.label)}<FilterChip label={chip.label} detail={chip.detail} title={chip.title} entries={chip.entries ?? menuTop} onclear={chip.onclear} />{/each}
      {#if filtering}
        <input
          class="in"
          placeholder="Filter {title}"
          aria-label="Filter {title}"
          bind:this={input}
          bind:value={text}
          oninput={() => onfilter?.(text)}
          onkeydown={filterKey}
        />
        <span class="fc">{found}</span>
        <button type="button" class="ib sm" aria-label="Close Filter" title="Close (Esc)" onclick={closeFilter}>{@html icons.x}</button>
      {/if}
{/snippet}

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section class="pane" aria-label={title} tabindex="-1" data-tool={id} bind:this={section} {onkeydown} onfocusin={(e) => enterPlace(place, e.currentTarget)} {onfocusout}>
  <div class="pane-h" class:tabbed={barInHead}>
    <!-- The title has all the room there is; the buttons that show on hover lie over its end instead of taking room. -->
    <div class="th">
      <span class="t">{title}</span>
      {#if count !== null}<span class="cnt">{count}</span>{/if}
      {#if barInHead}<div class="headbar">{@render bar?.()}</div>{/if}
      {#if wide && finding}
        <div class="headfind" class:beside={barInHead} role={filtering ? "search" : undefined}>{@render finder()}</div>
      {/if}
      <div class="ptools">
        {@render tools?.()}
      </div>
    </div>
    <Popup entries={menu} label="{title} Options" width={300}>
      {#snippet button({ open, toggle })}
        <button type="button" class="ib sm" aria-label="{title} Options" title="Options" aria-expanded={open} onclick={toggle}
          >{@html icons.dotsVertical}</button
        >
      {/snippet}
    </Popup>
    <button type="button" class="ib sm" aria-label="Hide {title}" title="Hide (Shift+Esc)" onclick={() => layout.hide(id)}
      >{@html icons.minus}</button
    >
  </div>
  {#if bar !== undefined && !barInHead}
    <div class="tabline">{@render bar()}</div>
  {/if}
  {#if finding && !wide}
    <!-- The line of the search field; the chip of a filter of the content stands in it too. -->
    <div class="findbar" role={filtering ? "search" : undefined}>
      {@render finder()}
    </div>
  {/if}
  <div class="pane-b" data-popup-bounds>{@render children()}</div>
</section>

<style>
  .pane {
    height: 100%;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    outline: none;
    background: var(--bg-island);
    border-radius: var(--radius-island);
  }
  .pane-h {
    flex: none;
    display: flex;
    align-items: center;
    gap: 2px;
    /* As high as the tab bar of the editor, its line at the same height. */
    height: var(--head-height);
    padding: 0 4px 0 12px;
    border-bottom: 1px solid var(--border);
    font-weight: 600;
    font-size: var(--size-ui);
    color: var(--text-strong);
  }
  /* The tabs stand on the head's line: it is drawn inside its foot, as under the editor tabs, so the active tab
     covers it. */
  .pane-h.tabbed {
    height: calc(var(--head-height) + 1px);
    border-bottom: 0;
    background: linear-gradient(var(--border), var(--border)) left bottom / 100% 1px no-repeat;
  }
  .headbar,
  .tabline {
    --tab-content: var(--bg-island);
    display: flex;
    align-items: stretch;
    min-width: 0;
    font-weight: 400;
  }
  .headbar {
    flex: 1;
    height: 100%;
    margin: 0 8px 0 14px;
  }
  .tabline {
    flex: none;
    height: 31px;
    padding: 2px 8px 0 4px;
    background: linear-gradient(var(--border), var(--border)) left bottom / 100% 1px no-repeat;
  }
  .headfind.beside {
    flex: none;
    max-width: 45%;
    margin-left: 0;
  }
  .th {
    position: relative;
    flex: 1;
    min-width: 0;
    height: 100%;
    display: flex;
    align-items: center;
  }
  .t {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .cnt {
    margin-left: 6px;
    font-weight: 400;
    font-size: var(--size-small);
    color: var(--text-muted);
  }
  .ptools {
    position: absolute;
    right: 0;
    top: 0;
    bottom: 0;
    display: flex;
    align-items: center;
    gap: 1px;
    /* Over the end of the title, which fades under them. */
    padding-left: 14px;
    background: linear-gradient(to right, transparent, var(--bg-island) 14px);
    opacity: 0;
    transition: opacity 0.16s ease;
    pointer-events: none;
  }
  .pane:hover .ptools,
  .pane:focus-within .ptools {
    opacity: 1;
    pointer-events: auto;
  }
  .findbar {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 4px 6px 4px 10px;
    border-bottom: 1px solid var(--border);
    background: var(--bg-child);
    flex: none;
  }
  /* Wide window: the same line inside the head, after the title, clear of the buttons that show on hover. */
  .headfind {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 4px;
    margin: 0 160px 0 16px;
    font-weight: 400;
  }
  .headfind .in {
    flex: 1;
    height: 24px;
    min-width: 0;
  }
  .findbar .in {
    flex: 1;
    height: 24px;
    min-width: 0;
  }
  .fc {
    font-size: var(--size-small);
    color: var(--text-muted);
    white-space: nowrap;
    padding: 0 4px;
    min-width: 62px;
    text-align: right;
  }
  .pane-b {
    flex: 1;
    min-height: 0;
    padding-bottom: 6px;
    position: relative;
  }
  @media (prefers-reduced-motion: reduce) {
    .ptools {
      transition: none;
    }
  }
</style>
