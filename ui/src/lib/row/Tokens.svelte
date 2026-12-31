<!-- An axiom of the core with entities by the names they show, carrying reference and per-token diagnostic attributes. Information diagnostics retain attributes without squiggles.
     `query`: the text of a filter, highlighted where it is in the axiom, also across the tokens; `changed`: parts of the axiom to
     highlight instead. -->
<script lang="ts">
  import type { TokenDto } from "../api/bindings";
  import { shownToken } from "../names.svelte";
  import Hit from "../tools/Hit.svelte";
  import { hitRanges, splitRanges, type Range } from "../tools/hit";
  import { classes, ids, type Mark } from "../problems/anchors";

  let { tokens, marks, query = "", changed }: { tokens: TokenDto[]; marks?: Map<number, Mark>; query?: string; changed?: Range[] } = $props();

  const parts = $derived(tokens.map((token) => (token.type === "Space" ? " " : shownToken(token))));
  const hits = $derived(changed === undefined ? hitRanges(parts, query) : splitRanges(parts, changed));
</script>

<span class="tokens">{#each tokens as token, i (i)}{@const mark = marks?.get(i)}{@const part = hits[i]}{#if token.type === "Entity"}<span
        class="ref k-{token.kind} {classes(mark)}"
        data-ref={token.iri}
        data-kind={token.kind}
        data-problems={ids(mark)}>{#if part}<Hit text={parts[i]} {part} />{:else}{parts[i]}{/if}</span
      >{:else if token.type === "Iri"}<span class="ref k-Iri {classes(mark)}" data-ref={token.iri} data-href={token.iri} data-problems={ids(mark)}>{#if part}<Hit text={parts[i]} {part} />{:else}{parts[i]}{/if}</span
      >{:else if token.type === "Space"}{#if part}<Hit text=" " {part} />{:else}{" "}{/if}{:else}<span class="k-{token.type} {classes(mark)}" data-problems={ids(mark)}>{#if part}<Hit text={parts[i]} {part} />{:else}{parts[i]}{/if}</span>{/if}{/each}</span>

<style>
  .tokens {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
</style>
