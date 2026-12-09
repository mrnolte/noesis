<!-- Core-rendered tokens carry reference and per-token diagnostic attributes. Information diagnostics retain attributes without squiggles. -->
<script lang="ts">
  import type { TokenDto } from "../api/bindings";
  import { classes, ids, type Mark } from "../problems/anchors";

  let { tokens, marks }: { tokens: TokenDto[]; marks?: Map<number, Mark> } = $props();
</script>

<span class="tokens">{#each tokens as token, i (i)}{@const mark = marks?.get(i)}{#if token.type === "Entity"}<span
        class="ref k-{token.kind} {classes(mark)}"
        data-ref={token.iri}
        data-kind={token.kind}
        data-problems={ids(mark)}>{token.text}</span
      >{:else if token.type === "Iri"}<span class="ref k-Iri {classes(mark)}" data-ref={token.iri} data-href={token.iri} data-problems={ids(mark)}>{token.text}</span
      >{:else if token.type === "Space"}{" "}{:else}<span class="k-{token.type} {classes(mark)}" data-problems={ids(mark)}>{token.text}</span>{/if}{/each}</span>

<style>
  .tokens {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
</style>
