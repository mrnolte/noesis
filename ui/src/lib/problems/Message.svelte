<!--
  Render a message of the core, or its pieces, as text and delegated reference attributes, without interpreting HTML.
  `plain`: in a button, whose words they are, the names only look like references; the button takes the pointer and the keys.
-->
<script lang="ts">
  import type { Message } from "../api/bindings";
  import { segments, type Segment } from "../i18n/i18n.svelte";
  import { toldApart } from "../paths";

  let { text, plain = false }: { text: Message | Segment[]; plain?: boolean } = $props();
  const pieces = $derived(Array.isArray(text) ? text : segments(text));

  /** The names of its files, those of one name told apart. */
  const files = $derived.by(() => {
    const paths = [...new Set(pieces.flatMap((piece) => (piece.type === "File" ? [piece.value] : [])))];
    const names = toldApart(paths, true);
    return new Map(paths.map((path, i) => [path, names[i]]));
  });

  /** What makes `value` a reference to follow, under the attribute `kind`. */
  const reference = (kind: "data-ref" | "data-href" | "data-file", value: string) => (plain ? {} : { [kind]: value, title: value });

  /** The short form of an IRI: its last segment. */
  function short(iri: string): string {
    const trimmed = iri.replace(/[#/]+$/, "");
    return trimmed.split(/[#/]/).pop() || iri;
  }
</script>

<span class="msg"
  >{#each pieces as segment, i (i)}{#if segment.type === "Text"}{segment.value}{:else if segment.type === "Entity"}<span
        class="ref k-Iri"
        {...reference("data-ref", segment.value)}>{short(segment.value)}</span
      >{:else if segment.type === "Ontology"}<span class="ref k-Iri" {...reference("data-href", segment.value)}>{segment.value}</span
      >{:else if segment.type === "File"}<span class="ref file" {...reference("data-file", segment.value)}>{files.get(segment.value)}</span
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
