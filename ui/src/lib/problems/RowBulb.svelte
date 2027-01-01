<!-- The light bulb of the row of a view in focus, from the marks of problems the row shows. -->
<script lang="ts">
  import { onDestroy, tick } from "svelte";
  import { BulbLookup, type Bulb } from "./bulb";
  import FixBulb from "./FixBulb.svelte";

  let { ids, content, onopen }: {
    /** The problems marked in the row now. */
    ids: () => string[];
    /** What the marks depend on: it is looked up again when this changes. */
    content: unknown;
    onopen: (ids: string[], bulb: HTMLElement) => void;
  } = $props();

  let bulb: Bulb | null = $state.raw(null);
  const lookup = new BulbLookup((found) => (bulb = found));
  onDestroy(() => lookup.end());

  $effect(() => {
    void content;
    // The marks are drawn first.
    void tick().then(() => lookup.look(ids));
  });
</script>

{#if bulb}
  {@const { ids: shown, error } = bulb}
  <FixBulb {error} onopen={(element) => onopen(shown, element)} />
{/if}
