<!--
  Markdown as the core read it, as a document: no HTML of the text is injected (formulas are KaTeX's markup of their
  TeX). It knows nothing of where the text comes from: where a link leads is up to `onlink`, and a link has no address
  the webview itself could go to.
-->
<script lang="ts">
  import type { Snippet } from "svelte";
  import type { TextBlock, TextRun } from "../api/bindings";
  import { codeRuns, formula } from "../row/literal";
  import { overlayScroll } from "../scroll/overlay";
  import { plainEnter } from "../shell/keys";
  import MarkdownImage from "./MarkdownImage.svelte";
  import { MarkdownImages } from "./markdownimages";

  let { blocks, onlink, image }: {
    blocks: TextBlock[];
    /** A link was clicked or entered; `href` as the blocks give it. */
    onlink: (href: string) => void;
    /** The address an image shows from, by its source as the blocks give it. */
    image: (src: string) => Promise<string>;
  } = $props();

  let doc: HTMLElement | undefined = $state();
  const images = new MarkdownImages((src) => image(src));

  /** Goes to the heading with the anchor `anchor`; `false` if there is none. */
  export function reveal(anchor: string): boolean {
    const heading = [...(doc?.querySelectorAll<HTMLElement>("[data-anchor]") ?? [])].find((it) => it.dataset.anchor === anchor);
    heading?.scrollIntoView({ block: "start" });
    heading?.focus({ preventScroll: true });
    return heading !== undefined;
  }

  function enter(event: KeyboardEvent, href: string) {
    if (!plainEnter(event)) return;
    event.preventDefault();
    onlink(href);
  }

  /** What is wider than `node` is reached with the keys only while there is something: no stop for the Tab key else. */
  function reached(node: HTMLElement) {
    if (typeof ResizeObserver === "undefined") return;
    const sizes = new ResizeObserver(() => (node.tabIndex = node.scrollWidth > node.clientWidth ? 0 : -1));
    sizes.observe(node);
    if (node.firstElementChild) sizes.observe(node.firstElementChild);
    return { destroy: () => sizes.disconnect() };
  }
</script>

{#snippet styled(text: string, bold: boolean, italic: boolean)}{#if bold}<strong>{@render styled(text, false, italic)}</strong
    >{:else if italic}<em>{text}</em>{:else}{text}{/if}{/snippet}

{#snippet runs(list: TextRun[])}{#each list as run, r (r)}{#if run.type === "Text"}{@render styled(run.text, run.bold, run.italic)}{:else if run.type === "Code"}<code
        >{run.text}</code
      >{:else if run.type === "Math"}{@const own = run.display && list.length === 1}{@const set = formula(run.tex, own)}{#if set !== null}<span
          class:own
          title={run.tex}>{@html set}</span
        >{:else}<code>{run.display ? `$$${run.tex}$$` : `$${run.tex}$`}</code>{/if}{:else if run.type === "Link"}{@render link(run.href, words, run.text || run.href)}{:else if run.type === "Image"}{#if run.href === null}{@render picture(run)}{:else}{@render link(run.href, picture, run)}{/if}{:else}{run.text}{/if}{/each}{/snippet}

{#snippet words(text: string)}{text}{/snippet}

{#snippet picture({ alt, src }: { alt: string; src: string })}<MarkdownImage {alt} {src} {images} />{/snippet}

{#snippet link<T>(href: string, content: Snippet<[T]>, of: T)}<span
    class="link"
    role="link"
    tabindex="0"
    title={href}
    onclick={() => onlink(href)}
    onkeydown={(event) => enter(event, href)}>{@render content(of)}</span
  >{/snippet}

{#snippet show(list: TextBlock[])}
  {#each list as block, b (b)}
    {#if block.type === "Paragraph"}
      <p>{@render runs(block.runs)}</p>
    {:else if block.type === "Heading"}
      <svelte:element this={`h${block.level}`} data-anchor={block.anchor} tabindex="-1">{@render runs(block.runs)}</svelte:element>
    {:else if block.type === "Code"}
      <pre>{#each codeRuns(block.text, block.highlights) as piece, c (c)}{#if piece.cls}<span class={piece.cls}>{piece.text}</span
            >{:else}{piece.text}{/if}{/each}</pre>
    {:else if block.type === "Rule"}
      <hr />
    {:else if block.type === "List"}
      {#if block.start === null}
        <ul>{@render items(block.items)}</ul>
      {:else}
        <ol start={block.start}>{@render items(block.items)}</ol>
      {/if}
    {:else if block.type === "Quote"}
      <blockquote>{@render show(block.blocks)}</blockquote>
    {:else}
      {@const align = block.align.map((side) => (side === "None" ? undefined : side.toLowerCase()))}
      <div class="table">
        <div class="wide" use:overlayScroll use:reached>
          <table>
            <thead><tr>{#each block.head as cell, c (c)}<th style:text-align={align[c]}>{@render runs(cell)}</th>{/each}</tr></thead>
            <tbody>
              {#each block.rows as row, r (r)}
                <tr>{#each row as cell, c (c)}<td style:text-align={align[c]}>{@render runs(cell)}</td>{/each}</tr>
              {/each}
            </tbody>
          </table>
        </div>
      </div>
    {/if}
  {/each}
{/snippet}

{#snippet items(list: TextBlock[][])}{#each list as item, i (i)}<li>{@render show(item)}</li>{/each}{/snippet}

<div class="doc" bind:this={doc}>{@render show(blocks)}</div>

<style>
  .doc {
    max-width: 860px;
    line-height: 1.6;
    overflow-wrap: anywhere;
  }
  .doc :global(:is(p, h1, h2, h3, h4, h5, h6, pre, ul, ol, blockquote, hr)),
  .table {
    margin: 0 0 12px;
  }
  /* Line breaks within a paragraph are those the author asked for. */
  p,
  .doc :global(:is(h1, h2, h3, h4, h5, h6)),
  th,
  td {
    white-space: pre-wrap;
  }
  .doc :global(:is(h1, h2, h3, h4, h5, h6)) {
    color: var(--text-strong);
    font-size: 1em;
    font-weight: 700;
    line-height: 1.3;
  }
  .doc :global(:is(h1, h2, h3, h4, h5, h6):not(:first-child)) {
    margin-top: 20px;
  }
  .doc :global(h1) {
    font-size: 1.7em;
  }
  .doc :global(h2) {
    font-size: 1.4em;
  }
  .doc :global(h3) {
    font-size: 1.15em;
  }
  ul,
  ol {
    padding-left: 2em;
  }
  li > :global(:is(p, ul, ol):not(:last-child)) {
    margin-bottom: 4px;
  }
  li > :global(:last-child) {
    margin-bottom: 0;
  }
  li:not(:last-child) {
    margin-bottom: 4px;
  }
  blockquote {
    padding-left: 12px;
    border-left: 3px solid var(--border);
    color: var(--text-muted);
  }
  blockquote > :global(:last-child) {
    margin-bottom: 0;
  }
  hr {
    border: 0;
    border-top: 1px solid var(--border);
  }
  pre,
  code {
    font-family: var(--font-mono);
    font-size: var(--size-mono);
    background: var(--bg-control);
    border-radius: var(--radius-small);
  }
  pre {
    padding: 8px 12px;
    white-space: pre-wrap;
  }
  code {
    padding: 0 4px;
  }
  .table {
    position: relative;
  }
  .wide {
    overflow-x: auto;
    /* Up and down the wheel scrolls the page, also over the table. */
    overscroll-behavior: none auto;
  }
  table {
    border-collapse: collapse;
    overflow-wrap: normal;
  }
  th,
  td {
    padding: 4px 10px;
    border: 1px solid var(--border);
    vertical-align: top;
  }
  th {
    color: var(--text-strong);
    font-weight: 700;
    text-align: left;
  }
  .own {
    display: block;
    text-align: center;
  }
  strong {
    color: var(--text-strong);
    font-weight: 700;
  }
  .link {
    color: var(--link);
    cursor: pointer;
    text-decoration: underline;
    text-underline-offset: 2px;
  }
  .link:hover {
    color: var(--link-hover);
  }
</style>
