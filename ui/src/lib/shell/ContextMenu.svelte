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
  export function menuAt(point: { x: number; y: number } | null, focused: Element | null): Pick<OpenMenu, "left" | "top" | "keyboard"> {
    if (point) return { left: point.x, top: point.y, keyboard: false };
    const rect = focused?.getBoundingClientRect();
    return { left: (rect?.left ?? 0) + 16, top: rect?.bottom ?? 0, keyboard: true };
  }

  /** Where the menu of the button stands that `press` pressed: at the pointer, or at the button if a key did it, which
   *  counts no clicks. */
  export function menuOf(press: MouseEvent): Pick<OpenMenu, "left" | "top" | "keyboard"> {
    return menuAt(press.detail === 0 ? null : { x: press.clientX, y: press.clientY }, press.currentTarget as Element);
  }
</script>

<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { language } from "../i18n/i18n.svelte";
  import MenuList from "./MenuList.svelte";
  import { rememberFocus } from "./tabbable";

  let { menu, onclose, minWidth = 200 }: { menu: OpenMenu; onclose: () => void; minWidth?: number } = $props();

  // Read before the first entry takes the focus.
  const giveBack = rememberFocus();

  function close() {
    onclose();
    giveBack();
  }

  // The entries were worded when the menu opened and would stay in that language, so another language closes it.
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
