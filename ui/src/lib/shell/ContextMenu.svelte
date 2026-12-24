<!-- Pointer- or keyboard-anchored menu. Outside press, Escape, external scroll, blur, resize and another language close it and restore focus. -->
<script lang="ts" module>
  import type { MenuEntry } from "./menu";

  /** An open context menu. */
  export interface OpenMenu {
    entries: MenuEntry[];
    left: number;
    top: number;
    label: string;
    /** Opened from the keyboard: the first entry takes the focus. */
    keyboard: boolean;
  }

  /** Where a menu stands: at the pointer `point`, or (from the keyboard, `null`) below the start of `focused`. */
  export function menuAt(point: { x: number; y: number } | null, focused: Element | null): { left: number; top: number; keyboard: boolean } {
    if (point) return { left: point.x, top: point.y, keyboard: false };
    const rect = focused?.getBoundingClientRect();
    return { left: (rect?.left ?? 0) + 16, top: rect?.bottom ?? 0, keyboard: true };
  }
</script>

<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { language } from "../i18n/i18n.svelte";
  import MenuList from "./MenuList.svelte";

  let { menu, onclose, minWidth = 200 }: { menu: OpenMenu; onclose: () => void; minWidth?: number } = $props();

  // Where the focus goes back to; read before the first entry takes it.
  const back = document.activeElement instanceof HTMLElement ? document.activeElement : null;

  function close() {
    onclose();
    if (back?.isConnected) back.focus({ preventScroll: true });
  }

  // Its entries are worded for the click that opened it: in another language it is no longer the menu of its place.
  const opened = untrack(language);
  $effect(() => {
    if (language() !== opened) untrack(close);
  });

  onMount(() => {
    const scrolled = (event: Event) => {
      // Scrolling in the menu itself (a long submenu) keeps it.
      if (event.target instanceof Element && event.target.closest(".menu-pop")) return;
      close();
    };
    document.addEventListener("scroll", scrolled, true);
    window.addEventListener("blur", close);
    window.addEventListener("resize", close);
    return () => {
      document.removeEventListener("scroll", scrolled, true);
      window.removeEventListener("blur", close);
      window.removeEventListener("resize", close);
    };
  });
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="back"
  onmousedown={close}
  oncontextmenu={(event) => {
    event.preventDefault();
    close();
  }}
></div>
<div class="ctx" style:--menu-min="{minWidth}px">
  <MenuList entries={menu.entries} left={menu.left} top={menu.top} label={menu.label} focusFirst={menu.keyboard} onclose={close} />
</div>

<style>
  .back {
    position: fixed;
    inset: 0;
    z-index: var(--z-menu);
  }
  .ctx {
    display: contents;
  }
  .ctx > :global(.menu-pop:first-child) {
    min-width: var(--menu-min);
  }
</style>
