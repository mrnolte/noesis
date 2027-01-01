<!-- Render core-parsed literal blocks without injecting literal HTML (formulas are KaTeX's markup of their TeX). Block
  gaps preserve raw-text spacing; references carry popup/navigation attributes. -->
<script lang="ts">
  import type { LiteralText, TextBlock, TextRun } from "../api/bindings";
  import { nameOr } from "../names.svelte";
  import { codeRuns, formula } from "./literal";

  let { text }: { text: LiteralText } = $props();

  /** The gap of the first leaf of `blocks`: a container (item, quote) carries it, so that its marker or border
   *  starts where its text does. */
  function firstGap(blocks: TextBlock[]): number {
    const first = blocks[0];
    if (!first) return 0;
    if (first.type === "List") return firstGap(first.items[0] ?? []);
    if (first.type === "Quote") return firstGap(first.blocks);
    return first.gap;
  }

  /** The room of `gap` lines, unless a container above carries it. */
  function room(gap: number, carried: boolean): string | undefined {
    return !carried && gap > 0 ? `${gap}lh` : undefined;
  }
</script>

{#snippet runs(list: TextRun[])}{#each list as run, r (r)}{#if run.type === "Text"}<span class:md-b={run.bold} class:md-i={run.italic}
        >{run.text}</span
      >{:else if run.type === "Code"}<code class="md-c">{run.text}</code
      >{:else if run.type === "Math"}{@const own = run.display && list.length === 1}{@const set = formula(run.tex, own)}{#if set !== null}<span
          class="md-m"
          class:md-md={own}
          title={run.tex}>{@html set}</span
        >{:else}<code class="md-c">{run.display ? `$$${run.tex}$$` : `$${run.tex}$`}</code>{/if}{:else if run.type === "Link"}<span
          class="md-a ref"
          data-href={run.href}
          title={run.href}>{run.text}</span
      >{:else}<span class="ref k-{run.kind} ent" data-ref={run.iri} data-kind={run.kind}>{run.own_text ? run.text : nameOr(run.iri, run.text)}</span
      >{/if}{/each}{/snippet}

<!-- `carried`: the container around carries the gap of the first block. -->
{#snippet blocks(list: TextBlock[], carried: boolean)}{#each list as block, b (b)}{@const own = carried && b === 0}{#if block.type === "Paragraph"}<span
        class="blk"
        style:margin-top={room(block.gap, own)}>{@render runs(block.runs)}</span
      >{:else if block.type === "Heading"}<span
        class="blk md-h md-h{Math.min(block.level, 3)}"
        role="heading"
        aria-level={block.level}
        style:margin-top={room(block.gap, own)}>{@render runs(block.runs)}</span
      >{:else if block.type === "Code"}<span class="blk md-pre" data-lang={block.lang} style:margin-top={room(block.gap, own)}
        >{#each codeRuns(block.text, block.highlights) as piece, p (p)}{#if piece.cls}<span class={piece.cls}>{piece.text}</span
            >{:else}{piece.text}{/if}{/each}</span
      >{:else if block.type === "Rule"}<span class="blk md-rule" role="separator" style:margin-top={room(block.gap, own)}
      ></span>{:else if block.type === "List"}<span class="blk" role="list"
        >{#each block.items as item, i (i)}<span
            class="blk item"
            role="listitem"
            style:margin-top={room(firstGap(item), own && i === 0)}
            ><span class="bullet" aria-hidden="true">{block.start === null ? "•" : `${block.start + i}.`}</span
            >{@render blocks(item, true)}</span
          >{/each}</span
      >{:else if block.type === "Table"}<span class="blk md-table" role="table" style:margin-top={room(block.gap, own)}
        >{#each [block.head, ...block.rows] as row, r (r)}<span class="md-row" role="row"
            >{#each row as cell, c (c)}<span
                class="md-cell"
                class:md-head={r === 0}
                role={r === 0 ? "columnheader" : "cell"}
                style:text-align={block.align[c] === "None" ? undefined : block.align[c]?.toLowerCase()}>{@render runs(cell)}</span
              >{/each}</span
          >{/each}</span
      >{:else}<span class="blk md-quote" role="blockquote" style:margin-top={room(firstGap(block.blocks), own)}
        >{@render blocks(block.blocks, true)}</span
      >{/if}{/each}{/snippet}

<span class="rt" class:md={text.markdown}>{@render blocks(text.blocks, false)}</span>

<style>
  .rt {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .blk {
    display: block;
    position: relative;
  }
  /* An empty item (`-` alone) still takes its line, as in the raw text. Numbers up to three digits fit the marker
     column; it right-aligns them before the text. */
  .item {
    padding-left: 2.2em;
    min-height: 1lh;
  }
  .bullet {
    position: absolute;
    left: 0;
    width: 1.8em;
    text-align: right;
    color: var(--text-faint);
  }
  /* Headings stand out by weight and size but keep the line height of the text, so that the raw text in the editor
     is as high as the rendered one; the sizes stay small for that. Levels 3 to 6 look alike (`md-h3`: weight only). */
  .md-h {
    font-weight: 700;
    color: var(--text-strong);
    line-height: 1lh;
  }
  .md-h1 {
    font-size: 1.2em;
  }
  .md-h2 {
    font-size: 1.1em;
  }
  .md-pre {
    font-family: var(--font-mono);
    font-size: var(--size-small);
    line-height: 1lh;
    background: var(--bg-control);
    border-radius: var(--radius-small);
    padding: 0 4px;
  }
  .md-rule {
    height: 1lh;
    background: linear-gradient(
      transparent calc(50% - 0.5px),
      var(--border) calc(50% - 0.5px),
      var(--border) calc(50% + 0.5px),
      transparent calc(50% + 0.5px)
    );
  }
  .md-quote {
    padding-left: 10px;
    border-left: 2px solid var(--border);
    color: var(--text-muted);
  }
  .md-table {
    display: table;
    border-collapse: collapse;
  }
  .md-row {
    display: table-row;
  }
  .md-cell {
    display: table-cell;
    padding: 2px 8px;
    border: 1px solid var(--border);
  }
  .md-head {
    font-weight: 700;
    color: var(--text-strong);
  }
  .md-b {
    font-weight: 700;
    color: var(--text-strong);
  }
  .md-i {
    font-style: italic;
  }
  .md-c {
    font-family: var(--font-mono);
    font-size: var(--size-small);
    background: var(--bg-control);
    border-radius: var(--radius-small);
    padding: 0 4px;
  }
  /* A formula takes the line it is written in: a `$$…$$` alone in its block (paragraph, heading, item) stands
     centered on that line, one within text stays in it, without the room KaTeX gives display formulas. A formula
     higher than a line (a large fraction) or a `$$` over several raw lines makes the shown text differ in height
     from the raw text. */
  .md-m :global(.katex) {
    font-size: 1.05em;
    line-height: 1lh;
  }
  .md-md {
    display: block;
    text-align: center;
  }
  .md-md :global(.katex-display) {
    margin: 0;
  }
  .md-a {
    color: var(--link);
    text-decoration: underline;
    text-underline-offset: 2px;
  }
  .ent {
    font-family: var(--font-mono);
    font-size: 0.93em;
  }
</style>
