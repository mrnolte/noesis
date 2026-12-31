<!--
  Help › Keyboard Shortcuts: every action with keys, under the heading of its group, with a filter by name or key.
  Read only; it lists what the registry binds on this system (moving in lists and trees is no action).
-->
<script lang="ts">
  import { onMount } from "svelte";
  import { overlayScroll } from "../scroll/overlay";
  import Dialog from "../shell/Dialog.svelte";
  import Hit from "../tools/Hit.svelte";
  import { app } from "./platform.svelte";
  import { ALL_ACTIONS, shortcutList } from "./registry";
  import { t } from "../i18n/i18n.svelte";

  let { onclose }: { onclose: () => void } = $props();

  const id = $props.id();
  let filter = $state("");
  let input: HTMLInputElement | undefined = $state();
  const groups = $derived(shortcutList(ALL_ACTIONS, app.info.platform, filter));

  onMount(() => input?.focus());
</script>

<Dialog title={t("action-shortcuts")} {onclose}>
  <input class="in" bind:this={input} bind:value={filter} spellcheck="false" placeholder={t("shortcuts-filter")} aria-label={t("filter-list")} />
  <!-- Takes the focus, so that the arrow keys scroll it. -->
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <div class="list" role="group" aria-label={t("action-shortcuts")} tabindex="0" use:overlayScroll>
    {#each groups as { group, rows }, at (group)}
      <h3 id="{id}-{at}">{group}</h3>
      <div role="list" aria-labelledby="{id}-{at}">
        {#each rows as row (row.id)}
          <div class="row" role="listitem">
            <span class="name"><Hit text={row.name} query={filter} /></span>
            <span class="keys">{#each row.keys as key, i (key)}{#if i > 0}<span class="or">{t("shortcuts-or")}</span>{/if}<kbd><Hit text={key} query={filter} /></kbd>{/each}</span>
          </div>
        {/each}
      </div>
    {:else}
      <p class="none">{t("shortcuts-none")}</p>
    {/each}
  </div>
  {#snippet footer()}
    <button type="button" class="btn pri" onclick={onclose}>{t("button-close")}</button>
  {/snippet}
</Dialog>

<style>
  .in {
    width: 100%;
    margin-bottom: 8px;
  }
  .list {
    width: 440px;
    max-height: 420px;
    overflow-y: auto;
    overscroll-behavior: none;
  }
  h3 {
    margin: 10px 0 4px;
    font-size: inherit;
    font-weight: 600;
    color: var(--text-muted);
  }
  .row {
    display: flex;
    gap: 12px;
    padding: 3px 0;
  }
  .name {
    flex: 1;
    min-width: 0;
  }
  .keys {
    display: flex;
    gap: 6px;
    align-items: baseline;
  }
  .or,
  .none {
    color: var(--text-muted);
  }
  kbd {
    font-family: inherit;
    color: var(--text-strong);
  }
</style>
