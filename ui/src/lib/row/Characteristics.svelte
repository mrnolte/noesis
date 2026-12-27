<!-- Property characteristics asserted by the closure. One that cannot change says why; one that holds has a lock then. -->
<script lang="ts">
  import type { FieldKind, Message, Row } from "../api/bindings";
  import { icons } from "../icons";
  import { tab } from "../view/context";
  import { t, worded } from "../i18n/i18n.svelte";

  let { groups }: { groups: { id: string; title: Message; rows: Row[]; add: FieldKind | null }[] } = $props();
  const ctx = tab();
</script>

<div class="ccs" role="group" aria-label={t("characteristics")}>
  {#each groups as group (group.id)}
    {@const on = group.rows.length > 0}
    {@const locked = group.rows.some((r) => !r.provenance.editable)}
    {@const enabled = group.add !== null && !locked && ctx.subject !== null}
    {@const why = locked ? t("characteristic-inherited") : ctx.ws.current === null ? t("new-no-current") : t("characteristic-read-only")}
    <button
      type="button"
      class="cc"
      class:on
      class:rod={!enabled}
      aria-pressed={on}
      disabled={!enabled}
      title={!enabled ? why : on ? t("characteristic-remove", { name: worded(group.title) }) : t("characteristic-make", { name: worded(group.title) })}
      onclick={() =>
        ctx.subject !== null && ctx.edit({ type: "AddToEntity", doc: ctx.ws.current, iri: ctx.subject, group: group.id }, { type: "Toggle", on: !on })}
    >
      {#if on && !enabled}<span class="lk">{@html icons.lock}</span>{/if}{worded(group.title)}
    </button>
  {/each}
</div>

<style>
  .ccs {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    /* The chips' frames where the fields' frames are: 7 px left of the text. */
    padding: 6px var(--scroll-guard) 8px calc(var(--indent) - 7px);
  }
  .cc {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 26px;
    padding: 0 11px;
    border: 1px solid var(--border-field);
    border-radius: var(--radius-round);
    background: none;
    color: var(--text-muted);
    cursor: pointer;
    font-size: var(--size-mono);
  }
  .cc:hover:not(:disabled) {
    border-color: var(--border-field-hover);
    color: var(--text);
  }
  .cc.on {
    background: var(--bg-select);
    border-color: var(--focus);
    color: var(--text-strong);
  }
  /* The edge has the color of the focus, which shows inside it. */
  .cc.on:focus-visible {
    outline-offset: -3px;
  }
  .cc.rod {
    cursor: not-allowed;
  }
  /* One that holds says something, also where it cannot be switched off. */
  .cc.rod:not(.on) {
    color: var(--text-dim);
  }
  .lk {
    display: inline-flex;
  }
  .lk :global(svg) {
    width: 11px;
    height: 11px;
  }
</style>
