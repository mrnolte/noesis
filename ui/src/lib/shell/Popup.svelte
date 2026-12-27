<!--
  Button-anchored menu or panel with an outside-press backdrop. Escape closes it, also while the focus is still on
  the button, and gives the focus back to the button. Opened with the keyboard, its first entry takes the focus;
  opened with the pointer, the button has it, as in the menus of the title bar, and the arrows go from there into the
  menu.
-->
<script lang="ts">
  import type { Snippet } from "svelte";
  import AnchoredPopup from "../popup/AnchoredPopup.svelte";
  import { arrowFocus } from "./keynav";
  import MenuList from "./MenuList.svelte";
  import { tabKey } from "./keys";
  import type { MenuEntry } from "./menu";

  let {
    entries = [],
    content,
    label,
    role = "menu",
    width = null,
    above = false,
    end = false,
    button,
  }: {
    /** The entries of a menu; without `content`. */
    entries?: MenuEntry[];
    /** Content of its own instead of entries, e.g. a list of tasks; it gets the function that closes the popup.
     *  Up and Down move the focus through its buttons; Tab closes a menu. */
    content?: Snippet<[() => void]>;
    label: string;
    /** The role of `content`: a menu, or a dialog for content with other controls. */
    role?: "menu" | "dialog";
    /** A fixed width of the first level, as the main menu has it (190 px). */
    width?: number | null;
    /** `content` opens above the button (in the status bar), else below it. */
    above?: boolean;
    /** `content` is aligned to the right edge of the button, else to its left edge. */
    end?: boolean;
    /** The button; `trigger` goes on its element: it opens the popup and says so. */
    button: Snippet<[{ open: boolean; trigger: Trigger }]>;
  } = $props();

  let at: { button: HTMLElement; left: number; top: number; keyboard: boolean } | null = $state(null);
  let anchor: HTMLSpanElement | undefined = $state();
  let panel: HTMLDivElement | undefined = $state();
  let menu: MenuList | undefined = $state();

  interface Trigger {
    "aria-haspopup": "menu" | "dialog";
    "aria-expanded": boolean;
    onclick: (event: MouseEvent) => void;
  }

  function toggle(event: MouseEvent) {
    if (at) {
      close();
      return;
    }
    const button = event.currentTarget as HTMLElement;
    const rect = button.getBoundingClientRect();
    // WebKit gives a pressed button no focus; without it the keys would go to what is behind the menu.
    button.focus({ preventScroll: true });
    // Opened with Enter or Space (no pointer): the first entry takes the focus.
    at = { button, left: rect.left, top: rect.bottom + 4, keyboard: event.detail === 0 };
  }

  function close() {
    at = null;
    anchor?.querySelector<HTMLButtonElement>("button")?.focus();
  }

  /** What the arrows move through: the entries of the menu, or the buttons of `content`. */
  function buttons(): HTMLButtonElement[] {
    if (menu) return menu.items();
    return [...(panel?.querySelectorAll<HTMLButtonElement>("button:not(:disabled):not([aria-disabled='true'])") ?? [])];
  }

  function onpanelkey(event: KeyboardEvent) {
    if (arrowFocus(buttons(), event) || role !== "menu" || !tabKey(event)) return;
    event.preventDefault();
    event.stopPropagation();
    close();
  }

  // Escape, and Tab for a menu, on the button closes it there; the window takes them where the focus is neither on the
  // button nor in a menu level (each takes its own).
  function onleave(event: KeyboardEvent) {
    if (at && !event.defaultPrevented && (event.key === "Escape" || (role === "menu" && tabKey(event)))) {
      event.preventDefault();
      event.stopPropagation();
      close();
    }
  }

  function onbuttonkey(event: KeyboardEvent) {
    if (at && role === "menu" && !event.defaultPrevented && arrowFocus(buttons(), event)) event.stopPropagation();
    else onleave(event);
  }
</script>

<svelte:window onkeydown={onleave} />

<!-- svelte-ignore a11y_no_static_element_interactions -->
<span class="anchor" bind:this={anchor} onkeydown={onbuttonkey}>{@render button({ open: at !== null, trigger: { "aria-haspopup": role, "aria-expanded": at !== null, onclick: toggle } })}</span>
{#if at}
  {#if content}
    <AnchoredPopup
      anchor={at.button}
      {label}
      {role}
      side={above ? "above" : "below"}
      {end}
      layer="menu"
      focus={at.keyboard}
      width={{ min: 240, max: 560 }}
      onclose={close}
    >
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div class="panel" bind:this={panel} onkeydown={onpanelkey}>{@render content(close)}</div>
    </AnchoredPopup>
  {:else}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="back" onmousedown={close}></div>
    <div class="level" style:--menu-width={width ? `${width}px` : null}>
      <MenuList bind:this={menu} {entries} left={at.left} top={at.top} {label} focusFirst={at.keyboard} onclose={close} />
    </div>
  {/if}
{/if}

<style>
  .anchor {
    display: contents;
  }
  .back {
    position: fixed;
    inset: 0;
    z-index: var(--z-menu);
  }
  .panel {
    display: contents;
  }
  /* Not a box of its own: in a flex row (title bar, tool window head) it would add a gap and move the buttons. */
  .level {
    display: contents;
  }
  .level > :global(.menu-pop:first-child) {
    min-width: var(--menu-width, 240px);
    width: var(--menu-width, auto);
  }
</style>
