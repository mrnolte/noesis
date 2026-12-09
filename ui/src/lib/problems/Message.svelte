<!--
  Render diagnostic segments as text and delegated reference attributes, without interpreting HTML.
-->
<script lang="ts">
  import type { RichText } from "../api/bindings";

  let { text }: { text: RichText } = $props();

  /** The short form of an IRI: its last segment. */
  function short(iri: string): string {
    const trimmed = iri.replace(/[#/]+$/, "");
    return trimmed.split(/[#/]/).pop() || iri;
  }
  function base(path: string): string {
    return path.replace(/\\/g, "/").split("/").pop() ?? path;
  }
</script>

<span class="msg"
  >{#each text as segment, i (i)}{#if segment.type === "Text"}{segment.value}{:else if segment.type === "Entity"}<span
        class="ref k-Iri"
        data-ref={segment.value}
        title={segment.value}>{short(segment.value)}</span
      >{:else if segment.type === "Ontology"}<span class="ref k-Iri" data-href={segment.value} title={segment.value}>{segment.value}</span
      >{:else if segment.type === "File"}<span class="ref file" data-file={segment.value} title={segment.value}>{base(segment.value)}</span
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
