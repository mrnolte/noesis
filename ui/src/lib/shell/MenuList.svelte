<!-- One menu level with keyboard navigation and recursive submenus; Tab closes the menu. It shifts or flips at the window edges. -->
<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import { icons } from "../icons";
  import { placeMenu } from "../popup/layout";
  import Avatar from "./Avatar.svelte";
  import { arrowFocus } from "./keynav";
  import { tabKey } from "./keys";
  import MenuList from "./MenuList.svelte";
  import type { MenuEntry } from "./menu";

  let {
    entries,
    left,
    top,
    flipLeft = null,
    label,
    focusFirst = false,
    focusRequests = 0,
    onclose,
    onback,
  }: {
    entries: MenuEntry[];
    left: number;
    top: number;
    /** For a submenu: where it goes if there is no room on the right (the parent's left edge). */
    flipLeft?: number | null;
    label: string;
    focusFirst?: boolean;
    /** For a submenu: how often the keyboard opened it; each time, also while it is open, its first entry takes the
     *  focus. */
    focusRequests?: number;
    /** Closes the whole menu. */
    onclose: () => void;
    /** Closes this level only (a submenu). */
    onback?: () => void;
  } = $props();

  let box: HTMLDivElement | undefined = $state();
  // Its size, measured whenever its entries change, and the window's: the place follows from them and the props, so
  // that new props (a submenu opened again) never undo a shift.
  let width = $state(0);
  let height = $state(0);
  /** Transparent until measured, so that it never shows at a place it leaves at once; it can take the focus already. */
  let measured = $state(false);
  let windowWidth = $state(window.innerWidth);
  let windowHeight = $state(window.innerHeight);
  const at = $derived(placeMenu({ left, top, flipLeft }, { width, height }, { width: windowWidth, height: windowHeight }));
  const removalColumn = $derived(entries.some((entry) => entry.kind === "item" && entry.remove));
  let open: { index: number; left: number; top: number; flip: number; focusRequests: number } | null = $state(null);

  function measure() {
    if (!box) return;
    const rect = box.getBoundingClientRect();
    width = rect.width;
    height = rect.height;
    measured = true;
  }

  $effect(() => {
    void entries;
    void tick().then(measure);
  });

  onMount(() => {
    // Read now: a menu closed at once (an entry run) has no props left after the tick.
    if (focusFirst) void tick().then(focusEntry);
  });

  $effect(() => {
    if (focusRequests === 0) return;
    untrack(() => void tick().then(focusEntry));
  });

  /** The first entry takes the focus, or the menu itself if none can be chosen: Escape and Tab must reach it. */
  function focusEntry() {
    (items()[0] ?? box)?.focus();
  }

  /** The entries of this level that can be chosen, without the buttons beside them and the levels opened from it. */
  export function items(): HTMLButtonElement[] {
    return [...(box?.querySelectorAll<HTMLButtonElement>(":scope > button.mi:not([aria-disabled='true']), :scope > .mrow > button.mi:not([aria-disabled='true'])") ?? [])];
  }

  function openSub(index: number, target: HTMLElement, keyboard: boolean) {
    const entry = entries[index];
    if (entry.kind !== "submenu" || entry.disabled) {
      open = null;
      return;
    }
    const rect = target.getBoundingClientRect();
    const before = open?.index === index ? open.focusRequests : 0;
    open = { index, left: rect.right + 2, top: rect.top - 5, flip: rect.left - 2, focusRequests: keyboard ? before + 1 : before };
  }

  function onkeydown(event: KeyboardEvent) {
    const list = items();
    const at = list.indexOf(document.activeElement as HTMLButtonElement);
    if (arrowFocus(list, event)) return;
    if (event.key === "ArrowRight" && at >= 0) {
      const index = Number(list[at].dataset.index);
      if (entries[index]?.kind === "submenu") {
        event.preventDefault();
        openSub(index, list[at], true);
      }
    } else if (event.key === "ArrowLeft" && onback) {
      event.preventDefault();
      event.stopPropagation();
      onback();
    } else if (event.key === "Delete" && at >= 0) {
      const entry = entries[Number(list[at].dataset.index)];
      if (entry?.kind === "item" && entry.remove) {
        event.preventDefault();
        entry.remove.run();
      }
    } else if (event.key === "Escape" || tabKey(event)) {
      event.preventDefault();
      event.stopPropagation();
      if (event.key === "Escape" && onback) onback();
      else onclose();
    }
  }

  function run(entry: MenuEntry) {
    if (entry.kind !== "item" || entry.disabled) return;
    if (!entry.keepOpen) onclose();
    entry.run();
  }
</script>

<svelte:window bind:innerWidth={windowWidth} bind:innerHeight={windowHeight} />

<div class="menu-pop" role="menu" tabindex="-1" aria-label={label} bind:this={box} style:left="{at.left}px" style:top="{at.top}px" style:opacity={measured ? undefined : "0"} {onkeydown}>
  {#each entries as entry, index (index)}
    {#if entry.kind === "separator"}
      <div class="msep"></div>
    {:else if entry.kind === "heading"}
      <div class="mlab" title={entry.title}>{entry.label}</div>
    {:else if entry.kind === "submenu"}
      <button
        type="button"
        class="mi"
        class:act={open?.index === index}
        role="menuitem"
        aria-haspopup="menu"
        aria-expanded={open?.index === index}
        aria-disabled={entry.disabled ? "true" : undefined}
        title={entry.title}
        data-index={index}
        data-action={entry.action}
        onmouseenter={(e) => openSub(index, e.currentTarget, false)}
        onclick={(e) => openSub(index, e.currentTarget, true)}
        >{#if entry.icon}<span class="sign" aria-hidden="true">{@html entry.icon}</span>{:else}<span class="chk"></span>{/if}{entry.label}<span class="kbd">{@html icons.caretRight}</span></button
      >
    {:else if entry.remove || (entry.avatar !== undefined && removalColumn)}
      {@const remove = entry.remove}
      <!-- Separate buttons keep removal outside the primary action. A menu holds entries only, so a screen reader does
           not see it: there Delete on the entry removes it. -->
      <div class="mrow" role="none">
        {@render item(entry, index)}
        {#if remove}
          <button
            type="button"
            class="ib sm mx"
            title={remove.title}
            aria-label="{remove.title}: {entry.label}"
            tabindex="-1"
            aria-hidden="true"
            onclick={(e) => {
              e.stopPropagation();
              remove.run();
            }}>{@html icons.x}</button
          >
        {:else}
          <span class="ib sm spacer" aria-hidden="true"></span>
        {/if}
      </div>
    {:else}
      {@render item(entry, index)}
    {/if}
  {/each}
</div>

{#snippet item(entry: Extract<MenuEntry, { kind: "item" }>, index: number)}
      <button
        type="button"
        class="mi"
        role={entry.toggle ? "menuitemcheckbox" : entry.checked !== undefined ? "menuitemradio" : "menuitem"}
        aria-keyshortcuts={entry.remove ? "Delete" : undefined}
        aria-checked={entry.checked !== undefined ? entry.checked !== "" : undefined}
        aria-disabled={entry.disabled ? "true" : undefined}
        title={entry.title}
        aria-description={entry.cut ? entry.title : undefined}
        data-index={index}
        data-action={entry.action}
        onmouseenter={() => (open = null)}
        onclick={() => run(entry)}
        >{#if entry.icon}<span class="sign {entry.tone ?? ''}" aria-hidden="true">{@html entry.icon}</span>{:else}<span class="chk">{entry.checked ?? ""}</span>{/if}{#if entry.avatar}<Avatar name={entry.avatar} size="sm" />{/if}{#if entry.badge}<span
            class="kb kb-{entry.badge.kind}"
            aria-hidden="true">{entry.badge.letter}</span
          >{/if}<span class="t"
          >{entry.label}</span
        >{#if entry.shortcut}<span class="kbd">{entry.shortcut}</span>{/if}{#if entry.icon && entry.checked}<span class="chk after">{entry.checked}</span>{/if}</button
      >
{/snippet}
{#if open}
  {@const sub = entries[open.index]}
  {#if sub.kind === "submenu"}
    {#key open.index}
      <MenuList
        entries={sub.items}
        left={open.left}
        top={open.top}
        flipLeft={open.flip}
        label={sub.label}
        focusRequests={open.focusRequests}
        {onclose}
        onback={() => {
          const index = open?.index;
          open = null;
          items()
            .find((b) => Number(b.dataset.index) === index)
            ?.focus();
        }}
      />
    {/key}
  {/if}
{/if}

<style>
  .menu-pop {
    position: fixed;
    z-index: var(--z-menu);
    width: max-content;
    max-width: calc(100vw - 16px);
    box-sizing: border-box;
  }
  .mi {
    height: auto;
    min-height: 28px;
  }
  .mi.act {
    background: var(--bg-select);
  }
  .mi .kb {
    margin-right: 7px;
  }
  .sign {
    display: inline-flex;
    flex: none;
    width: 14px;
    color: var(--text-muted);
  }
  .sign :global(svg) {
    width: 14px;
    height: 14px;
  }
  .sign.Error {
    color: var(--error);
  }
  .sign.Warning {
    color: var(--squiggle-warning);
  }
  .sign.WeakWarning {
    color: var(--squiggle-weak);
  }
  .chk.after {
    justify-content: flex-end;
    margin-left: auto;
  }
  /* An entry too long for the window goes on in the next line. */
  .mi .t {
    white-space: normal;
    overflow-wrap: anywhere;
  }
  /* Reserve a separate column for removal, leaving the path visible. */
  .mrow {
    display: flex;
    align-items: center;
    gap: 2px;
    padding-right: 2px;
    border-radius: var(--radius-control);
  }
  .mrow:hover,
  .mrow:focus-within {
    background: var(--bg-select);
  }
  .mrow > .mi {
    flex: 1;
    min-width: 0;
    background: none;
  }
  .spacer {
    flex: none;
    visibility: hidden;
  }
  .mx {
    flex: none;
    opacity: 0;
  }
  .mrow:hover .mx,
  .mrow:focus-within .mx {
    opacity: 1;
  }
  .mi .kbd :global(svg) {
    width: 10px;
    height: 10px;
  }
</style>
