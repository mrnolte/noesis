<!--
  Render a message of the core, or its pieces, as text and delegated reference attributes, without interpreting HTML.
  `plain`: in a button, whose words they are, names only look like references; the button takes the pointer and the keys.
  It names entities as a menu with the same entry does.
  `cut`: there, long names are cut; the caller has all of them in a tip ({@link labelsOf}).
  `query`: the text of a filter, highlighted where it is in the words that show, also across the pieces.
-->
<script lang="ts">
  import type { Message } from "../api/bindings";
  import { segments, type Segment } from "../i18n/i18n.svelte";
  import { labelNameOf, nameOf } from "../names.svelte";
  import { toldApart } from "../paths";
  import Hit from "../tools/Hit.svelte";
  import { hitRanges } from "../tools/hit";

  let { text, plain = false, cut = false, query = "" }: { text: Message | Segment[]; plain?: boolean; cut?: boolean; query?: string } = $props();
  const pieces = $derived(Array.isArray(text) ? text : segments(text));

  /** The names of its files, those of one name told apart. */
  const files = $derived.by(() => {
    const paths = [...new Set(pieces.flatMap((piece) => (piece.type === "File" ? [piece.value] : [])))];
    const names = toldApart(paths, true);
    return new Map(paths.map((path, i) => [path, names[i]]));
  });

  /** What makes `value` a reference to follow, under the attribute `kind`. */
  const reference = (kind: "data-ref" | "data-href" | "data-file", value: string) => (plain ? {} : { [kind]: value, title: value });

  /** What shows of each piece. */
  const words = $derived(pieces.map(({ type, value }) => (type === "Entity" ? (plain ? labelNameOf(value, cut) : nameOf(value)) : type === "File" ? (files.get(value) ?? value) : value)));
  const hits = $derived(hitRanges(words, query));
</script>

<span class="msg"
  >{#each pieces as segment, i (i)}{@const shown = words[i]}{@const part = hits[i]}{#if segment.type === "Text"}<Hit text={shown} {part} />{:else if segment.type === "Entity"}<span
        class="ref k-Iri"
        {...reference("data-ref", segment.value)}><Hit text={shown} {part} /></span
      >{:else if segment.type === "Ontology"}<span class="ref k-Iri" {...reference("data-href", segment.value)}><Hit text={shown} {part} /></span
      >{:else if segment.type === "File"}<span class="ref file" {...reference("data-file", segment.value)}><Hit text={shown} {part} /></span
      >{:else}<code><Hit text={shown} {part} /></code>{/if}{/each}</span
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
