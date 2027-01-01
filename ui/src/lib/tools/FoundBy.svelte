<!-- What a search found a row by where the row does not show it (`foundby.ts`): whole, small and grey behind its words,
     with the match marked. -->
<script lang="ts">
  import { t } from "../i18n/i18n.svelte";
  import Hit from "./Hit.svelte";

  let { text, query }: { text: string | null; query: string } = $props();
</script>

{#if text !== null}{" "}<span class="by" title={t("found-by")}><Hit {text} {query} /></span>{/if}

<style>
  .by {
    color: var(--text-faint);
    font-size: var(--size-small);
    overflow-wrap: anywhere;
  }
</style>
