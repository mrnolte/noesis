<!-- Active-filter summary: open filter options or clear the filter. -->
<script lang="ts">
  import { onDestroy, tick } from "svelte";
  import { icons } from "../icons";
  import type { MenuEntry } from "./menu";
  import Popup from "./Popup.svelte";
  import { t } from "../i18n/i18n.svelte";
  import { rememberFocus } from "./tabbable";

  let {
    label,
    detail = "",
    title,
    entries,
    onclear,
  }: { label: string; detail?: string; title: string; entries: MenuEntry[]; onclear?: (() => void) | null } = $props();

  /** Hands the focus on that the chip had: it goes with its filter, also while its menu is open or by its own button. */
  let handOn: (() => void) | null = null;
  onDestroy(() => {
    void tick().then(() => {
      if (document.activeElement === null || document.activeElement === document.body) handOn?.();
    });
  });
</script>

<Popup {entries} label={t("filter-options")} width={300}>
  {#snippet button({ open, trigger })}
    <span class="pill fchip" class:on={open} role="status" onfocusin={() => (handOn = rememberFocus())}>
      <button type="button" class="fmain" {title} aria-label={t("filter-change", { what: label })} {...trigger}>
        <span class="fi" aria-hidden="true">{@html icons.funnel}</span><span class="fl">{label}</span>{#if detail}<span class="fd">{detail}</span>{/if}
      </button>
      {#if onclear}<button type="button" class="fx" aria-label={t("show-everything")} title={t("show-everything")} onclick={onclear}>{@html icons.x}</button>{/if}
    </span>
  {/snippet}
</Popup>

<style>
  .fchip {
    height: 20px;
    max-width: 200px;
    padding: 0;
    color: var(--text);
    font-size: var(--size-small);
  }
  .fchip:hover,
  .fchip.on {
    background: var(--bg-select);
  }
  .fmain {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    min-width: 0;
    height: 100%;
    padding: 0 6px;
    border: 0;
    background: none;
    color: var(--text);
    font: inherit;
    cursor: pointer;
  }
  .fi {
    display: inline-flex;
    flex: none;
    color: var(--text-soft);
  }
  .fi :global(svg) {
    width: 11px;
    height: 11px;
  }
  .fl {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .fd {
    color: var(--text-soft);
  }
  .fmain:has(+ .fx) {
    padding-right: 4px;
  }
  .fx {
    display: inline-flex;
    flex: none;
    align-items: center;
    justify-content: center;
    width: 16px;
    height: 16px;
    margin-right: 2px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-small);
    background: none;
    color: var(--text-soft);
    cursor: pointer;
  }
  .fx:hover {
    background: var(--hover-tint);
    color: var(--text);
  }
  .fx :global(svg) {
    width: 9px;
    height: 9px;
  }
</style>
