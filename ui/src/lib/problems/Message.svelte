<!--
  Render a message of the core, or its pieces, as text and delegated reference attributes, without interpreting HTML.
-->
<script lang="ts">
  import type { Message } from "../api/bindings";
  import { segments, type Segment } from "../i18n/i18n.svelte";
  import { toldApart } from "../paths";

  let { text }: { text: Message | Segment[] } = $props();
  const pieces = $derived(Array.isArray(text) ? text : segments(text));

  /** The names of its files, those of one name told apart. */
  const files = $derived.by(() => {
    const paths = [...new Set(pieces.flatMap((piece) => (piece.type === "File" ? [piece.value] : [])))];
    const names = toldApart(paths, true);
    return new Map(paths.map((path, i) => [path, names[i]]));
  });

  /** The short form of an IRI: its last segment. */
  function short(iri: string): string {
    const trimmed = iri.replace(/[#/]+$/, "");
    return trimmed.split(/[#/]/).pop() || iri;
  }
</script>

<span class="msg"
  >{#each pieces as segment, i (i)}{#if segment.type === "Text"}{segment.value}{:else if segment.type === "Entity"}<span
        class="ref k-Iri"
        data-ref={segment.value}
        title={segment.value}>{short(segment.value)}</span
      >{:else if segment.type === "Ontology"}<span class="ref k-Iri" data-href={segment.value} title={segment.value}>{segment.value}</span
      >{:else if segment.type === "File"}<span class="ref file" data-file={segment.value} title={segment.value}>{files.get(segment.value)}</span
      >{:else}<code>{segment.value}</code>{/if}{/each}</span
>

<style>
  .msg {
    overflow-wrap: anywhere;
  }
  code {
    font-family: var(--font-mono);
    font-size: 0.95em;
  }
</style>
