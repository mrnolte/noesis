<!--
  Shared dialog frame with title, content and footer. Escape and backdrop clicks close it; the owner hears which.
  While it is open, it is modal: the rest of the window is inert, Tab goes round in it and the keys of the window wait.
  Cleanup restores the previous focus if no other element has taken focus.
-->
<script module lang="ts">
  /** What asked for the dialog to close. */
  export type ClosedBy = "escape" | "backdrop" | "button";
</script>

<script lang="ts">
  import { onMount, type Snippet } from "svelte";
  import { icons } from "../icons";
  import { overlayScroll } from "../scroll/overlay";
  import { composing, plainEnter } from "./keys";
  import { pushModal, trapTab } from "./modal";
  import { t } from "../i18n/i18n.svelte";

  /** From how many characters on a title could leave no room for what is below it: it scrolls. */
  const LONG_TITLE = 300;

  let {
    title,
    onsubmit,
    submitReady = true,
    onearly,
    busy = false,
    compact = false,
    wide = false,
    onclose,
    children,
    footer,
    head,
  }: {
    title: string;
    onsubmit?: () => void;
    submitReady?: boolean;
    /** Enter while it is not ready. */
    onearly?: () => void;
    busy?: boolean;
    compact?: boolean;
    /** Large, of one size whatever it shows; its content lays out the space itself. */
    wide?: boolean;
    onclose: (by: ClosedBy) => void;
    children: Snippet;
    footer?: Snippet;
    /** Optional title content, e.g. a badge; `title` remains the accessible label. */
    head?: Snippet;
  } = $props();

  let box: HTMLDivElement | undefined = $state();
  let dim: HTMLDivElement | undefined = $state();

  onMount(() => {
    const frame = box;
    if (!frame) return;
    return pushModal(frame, dim, () => {
      const first =
        frame.querySelector<HTMLElement>(".dlg-f .btn.pri:not(:disabled)") ??
        frame.querySelector<HTMLElement>(".dlg-c :is(input, textarea, select):not(:disabled)") ??
        frame.querySelector<HTMLElement>(".dlg-f .btn:not(:disabled)") ??
        frame;
      first.focus();
    });
  });

  function onkeydown(event: KeyboardEvent) {
    if (box && trapTab(box, event)) return;
    if (event.defaultPrevented || composing(event)) return;
    if (
      plainEnter(event) && onsubmit && event.target instanceof Element &&
      !event.target.closest("button, summary, textarea, select, a[href], [contenteditable]:not([contenteditable=false]), [role=listbox], [role=combobox], [role=tree]")
    ) {
      event.preventDefault();
      if (event.repeat || busy) return;
      if (submitReady) onsubmit();
      else onearly?.();
      return;
    }
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      onclose("escape");
    }
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="dim" class:compact bind:this={dim} onclick={() => onclose("backdrop")}></div>
<div class="dlg" class:compact class:wide role="dialog" aria-modal="true" aria-label={title} aria-busy={busy || undefined} tabindex="-1" bind:this={box} {onkeydown}>
  {#if !compact}
    <div class="dlg-h">
      <span class="t" class:long={title.length > LONG_TITLE}>{#if head}{@render head()}{:else}{title}{/if}</span>
      <button type="button" class="ib sm" aria-label={t("button-close")} title={t("button-close-esc")} onclick={() => onclose("button")}>{@html icons.x}</button>
    </div>
  {/if}
  <div class="dlg-c" use:overlayScroll>{@render children()}</div>
  {#if footer}<div class="dlg-f">{@render footer()}</div>{/if}
</div>

<style>
  .dim {
    position: fixed;
    inset: 0;
    z-index: var(--z-dialog);
    background: var(--bg-dim);
  }
  .dlg {
    position: fixed;
    z-index: var(--z-dialog);
    left: 50%;
    top: 50%;
    transform: translate(-50%, -50%);
    width: max-content;
    min-width: min(360px, calc(100% - 40px));
    max-width: min(660px, calc(100% - 40px));
    max-height: calc(100% - 40px);
    display: flex;
    flex-direction: column;
    background: var(--bg-island);
    border: 1px solid var(--border-popup);
    border-radius: var(--radius-island);
    box-shadow: var(--shadow-dialog);
    overflow: hidden;
    outline: none;
  }
  .dim.compact {
    z-index: calc(var(--z-dialog) + 10);
    background: transparent;
  }
  .dlg.compact {
    z-index: calc(var(--z-dialog) + 10);
    top: 18%;
    transform: translateX(-50%);
    width: min(440px, calc(100% - 40px));
    min-width: 0;
  }
  .compact .dlg-c {
    padding: 0;
    line-height: inherit;
  }
  .dlg.wide {
    width: min(880px, calc(100% - 40px));
    max-width: none;
    height: min(600px, calc(100% - 40px));
  }
  .wide .dlg-c {
    display: flex;
    flex-direction: column;
    overflow: hidden;
    padding: 0;
    border-block: 1px solid var(--border);
  }
  .wide .dlg-f {
    padding-top: 10px;
    padding-bottom: 10px;
  }
  .dlg:global([inert]),
  .dim:global([inert]),
  :global([inert]) .dlg,
  :global([inert]) .dim {
    visibility: hidden;
  }
  .dlg-h {
    flex: none;
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 40px;
    padding: 0 8px 0 18px;
    font-weight: 600;
  }
  .t {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .t.long {
    max-height: 40vh;
    overflow: auto;
    overscroll-behavior: none;
  }
  .dlg-c {
    flex: 1;
    min-height: 0;
    overflow: auto;
    overscroll-behavior: none;
    padding: 14px 18px 18px;
    color: var(--text-soft);
    line-height: 1.5;
  }
  .dlg-f {
    flex: none;
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    align-items: center;
    gap: 8px;
    padding: 4px 14px 14px;
  }
</style>
