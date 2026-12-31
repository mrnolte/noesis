<!-- Core-rendered tokens carry reference and per-token diagnostic attributes. Information diagnostics retain attributes without squiggles.
     `query`: the text of a filter, highlighted where it is in the axiom, also across the tokens. -->
<script lang="ts">
  import type { TokenDto } from "../api/bindings";
  import Hit from "../tools/Hit.svelte";
  import { hitRanges, splitRange, type Range } from "../tools/hit";
  import { classes, ids, type Mark } from "../problems/anchors";

  let { tokens, marks, query = "", change }: { tokens: TokenDto[]; marks?: Map<number, Mark>; query?: string; change?: Range | null } = $props();

  const parts = $derived(tokens.map((token) => (token.type === "Space" ? " " : token.text)));
  const hits = $derived(change === undefined ? hitRanges(parts, query) : splitRange(parts, change));
</script>

<span class="tokens">{#each tokens as token, i (i)}{@const mark = marks?.get(i)}{@const part = hits[i]}{#if token.type === "Entity"}<span
        class="ref k-{token.kind} {classes(mark)}"
        data-ref={token.iri}
        data-kind={token.kind}
        data-problems={ids(mark)}>{#if part}<Hit text={token.text} {part} />{:else}{token.text}{/if}</span
      >{:else if token.type === "Iri"}<span class="ref k-Iri {classes(mark)}" data-ref={token.iri} data-href={token.iri} data-problems={ids(mark)}>{#if part}<Hit text={token.text} {part} />{:else}{token.text}{/if}</span
      >{:else if token.type === "Space"}{#if part}<Hit text=" " {part} />{:else}{" "}{/if}{:else}<span class="k-{token.type} {classes(mark)}" data-problems={ids(mark)}>{#if part}<Hit text={token.text} {part} />{:else}{token.text}{/if}</span>{/if}{/each}</span>

<style>
  .tokens {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
</style>
