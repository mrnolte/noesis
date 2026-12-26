<!-- Declaring ontologies share one row. Editable declarations have a remove action; each tag is an ontology reference. -->
<script lang="ts">
  import type { Row } from "../api/bindings";
  import { icons } from "../icons";
  import { tab } from "../view/context";
  import LockMark from "./LockMark.svelte";
  import { classes, ids } from "../problems/anchors";
  import { msg, t } from "../i18n/i18n.svelte";

  let { rows }: { rows: Row[] } = $props();
  const ctx = tab();

  function remove(row: Row, name: string) {
    void ctx.run(msg("undo-remove-declaration", { name }), [{ type: "RemoveComponent", id: row.id }]);
  }

  /** Called by the list for Enter and Delete: nothing, the tags have their own controls. */
  export function act() {}
</script>

<div class="decl" role="list" aria-label={t("declarations-of")}>
  {#each rows as row (row.id.doc + ":" + row.id.key)}
    {@const doc = ctx.ws.documents.get(row.provenance.doc)}
    {@const name = doc?.name ?? "…"}
    <span
      class="ont {ctx.ws.tagClass(row.provenance.doc)}"
      class:cur={row.provenance.doc === ctx.ws.current}
      role="listitem"
      data-doc={row.provenance.doc}
      title={doc ? row.provenance.editable ? doc.name : t("read-only-named", { name: doc.name }) : t("kind-ontology")}
    >
      <span class="od"></span>{#if ctx.subject !== null}{@const mark = ctx.problems.declaration(row.provenance.doc, ctx.subject)}<span class={classes(mark)} data-problems={ids(mark)}>{name}</span>{:else}{name}{/if}
      {#if row.provenance.editable}
        <button type="button" class="rm" title={t("declaration-remove", { file: name })} aria-label={t("declaration-remove", { file: name })} onclick={() => remove(row, name)}>{@html icons.x}</button>
      {:else}
        <LockMark doc={row.provenance.doc} title={t("read-only-of", { name })} small />
      {/if}
    </span>
  {/each}
</div>

<style>
  .decl {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    padding: 4px var(--scroll-guard) 4px var(--row-indent, 0);
  }
  .rm {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 14px;
    height: 14px;
    margin: 0 -3px 0 0;
    padding: 0;
    border: 0;
    border-radius: var(--radius-small);
    background: none;
    color: var(--text-faint);
    cursor: pointer;
  }
  .rm:hover {
    color: var(--text);
    background: var(--hover-tint);
  }
  .rm :global(svg) {
    width: 10px;
    height: 10px;
  }
</style>
