<!--
  A panel anchored to an element, the one way for such panels. It lies in the layer of its kind, placed by its
  measured size within the window and again when the window or the panel changes size or the anchor moves (a row that
  changes its place): it never points at what took the place of its anchor. Escape closes it, also while
  the focus is still on the anchor, and so does a press beside it; the focus then goes back to the anchor if it was in
  the panel and the anchor still stands. Tab goes round in a dialog the rest of the window waits for. Opened, its `data-autofocus` element or else its first control takes the
  focus, unless `focus` is off (a menu opened with the pointer keeps the focus on its button).
-->
<script lang="ts" module>
  /** The anchored popups open, the last opened last: Escape closes only that one. */
  const opened: object[] = [];
</script>

<script lang="ts">
  import { onDestroy, onMount, tick, type Snippet } from "svelte";
  import { composing } from "../shell/keys";
  import { trapTab } from "../shell/modal";
  import { CONTEXT, inside, place, placeSide, type Box, type Placed } from "./layout";
  import { portal } from "./portal";

  let {
    anchor,
    label,
    heading,
    role = "dialog",
    side = "below",
    end = false,
    width,
    height = CONTEXT.maxHeight,
    layer = "pick",
    outside,
    focus = true,
    onclose,
    children,
  }: {
    /** The element it belongs to, or a box (beside a menu, where no element stays). */
    anchor: HTMLElement | Box;
    label: string;
    /** A line above the content. */
    heading?: string;
    role?: "dialog" | "menu" | "group";
    /** Below or above the anchor (each while it fits there), or beside it (a chooser beside its menu). */
    side?: "below" | "above" | "beside";
    /** Lined up with the right edge of the anchor. */
    end?: boolean;
    /** The widths it may take; the content's width within them. */
    width?: { min: number; max: number };
    /** The most height; higher content scrolls. */
    height?: number;
    /** `pick`: a popup of an editor or dialog, above dialogs; `menu`: one of a menu, in the layer of the menus. */
    layer?: "pick" | "menu";
    /** A selector of elements a press on does not close it (the menu beside it). Without a backdrop then: the rest
     *  of the window stays usable. */
    outside?: string;
    focus?: boolean;
    onclose: () => void;
    children: Snippet;
  } = $props();

  let panel: HTMLDivElement | undefined = $state();
  let at: Placed | null = $state(null);
  /** Whether the focus is in the panel: only then does it go back to the anchor. It stays so while the focus goes
   *  nowhere (the window loses it, the panel is removed with it). */
  let focused = false;
  /** The side below or above the anchor chosen at first: content growing later scrolls instead of jumping over it. A
   *  new window size chooses again. */
  let kept: "below" | "above" | undefined;

  const element = $derived(anchor instanceof HTMLElement ? anchor : null);

  function box(): Box | null {
    if (!element) return anchor as Box;
    return element.isConnected ? element.getBoundingClientRect() : null;
  }

  function measure() {
    const rect = box();
    if (!panel || !rect) return;
    const area = inside(null, window.innerWidth, window.innerHeight);
    const own = panel.getBoundingClientRect();
    const natural = { width: own.width, height: Math.max(own.height, panel.scrollHeight) };
    const limits = {
      minWidth: width?.min ?? CONTEXT.minWidth,
      maxWidth: width?.max ?? CONTEXT.maxWidth,
      maxHeight: height,
      prefer: side === "beside" ? undefined : (kept ?? side),
      keep: kept !== undefined,
      end,
    };
    if (side === "beside") {
      at = placeSide(rect, rect.top, area, natural.width, natural.height, limits);
      return;
    }
    at = place(rect, area, natural.width, natural.height, limits);
    kept = at.top >= rect.bottom ? "below" : "above";
  }

  function resized() {
    kept = undefined;
    measure();
  }

  function close() {
    onclose();
  }

  function onkeydown(event: KeyboardEvent) {
    if (role === "dialog" && !outside && panel && !event.defaultPrevented) trapTab(panel, event);
  }

  // Registered when created, not when mounted: a popup within another one's content mounts first but opens last.
  const token = {};
  opened.push(token);
  onDestroy(() => opened.splice(opened.indexOf(token), 1));

  onMount(() => {
    const own = element;
    measure();
    // Read now: a popup closed before the tick has no props left.
    const take = focus;
    // Once placed: a panel still hidden takes no focus.
    void tick().then(() => {
      if (!take || !panel?.isConnected) return;
      const first =
        panel.querySelector<HTMLElement>("[data-autofocus]") ??
        panel.querySelector<HTMLElement>(
          "input:not(:disabled), textarea:not(:disabled), select:not(:disabled), button:not(:disabled), [tabindex]:not([tabindex='-1'])",
        ) ??
        panel;
      first.focus();
    });
    const onkey = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.defaultPrevented || composing(event) || opened.at(-1) !== token) return;
      const active = document.activeElement;
      const ours = !active || active === document.body || panel?.contains(active) || element?.contains(active);
      if (!ours) return;
      event.preventDefault();
      event.stopImmediatePropagation();
      close();
    };
    const onpress = (event: PointerEvent) => {
      const target = event.target instanceof Element ? event.target : null;
      if (!target || panel?.contains(target) || element?.contains(target) || (outside && target.closest(outside))) return;
      close();
    };
    const grown = new (globalThis.ResizeObserver ?? class { observe() {} disconnect() {} })(() => measure());
    if (panel) grown.observe(panel);
    let stood = own?.getBoundingClientRect();
    let frame = 0;
    const follow = () => {
      frame = requestAnimationFrame(follow);
      const now = own?.isConnected ? own.getBoundingClientRect() : undefined;
      if (!now || !stood || (now.top === stood.top && now.left === stood.left)) return;
      stood = now;
      measure();
    };
    if (own) frame = requestAnimationFrame(follow);
    window.addEventListener("keydown", onkey, true);
    window.addEventListener("resize", resized);
    if (outside) document.addEventListener("pointerdown", onpress, true);
    return () => {
      grown.disconnect();
      cancelAnimationFrame(frame);
      window.removeEventListener("keydown", onkey, true);
      window.removeEventListener("resize", resized);
      document.removeEventListener("pointerdown", onpress, true);
      const active = document.activeElement;
      const left = !active || active === document.body || panel?.contains(active);
      if (focused && left && own?.isConnected) own.focus();
    };
  });
</script>

<div class="anchored" use:portal style:z-index="var(--z-{layer})">
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  {#if !outside}<div class="back" role="presentation" onclick={close}></div>{/if}
  <div
    class="pop {layer}"
    {role}
    aria-label={label}
    tabindex="-1"
    bind:this={panel}
    {onkeydown}
    style:left={at ? `${at.left}px` : null}
    style:top={at ? `${at.top}px` : null}
    style:min-width={at ? `${at.minWidth}px` : null}
    style:max-width={at ? `${at.maxWidth}px` : null}
    style:max-height={at ? `${at.maxHeight}px` : null}
    style:visibility={at ? null : "hidden"}
    onfocusin={() => (focused = true)}
    onfocusout={(event) => {
      if (event.relatedTarget instanceof Node) focused = panel?.contains(event.relatedTarget) ?? false;
    }}
  >
    {#if heading}<div class="pop-head">{heading}</div>{/if}
    {@render children()}
  </div>
</div>

<style>
  .anchored {
    position: fixed;
    inset: 0;
    pointer-events: none;
  }
  .back {
    position: absolute;
    inset: 0;
    pointer-events: auto;
  }
  .pop {
    position: absolute;
    display: flex;
    flex-direction: column;
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: none;
    padding: 4px;
    background: var(--bg-popup);
    border: 1px solid var(--border-popup);
    border-radius: var(--radius-popup);
    box-shadow: var(--shadow-popup);
    pointer-events: auto;
    outline: none;
  }
  .pop.menu {
    box-shadow: var(--shadow-menu);
  }
</style>
