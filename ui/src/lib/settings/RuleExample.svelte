<!--
  The example of a rule: what it finds, and the same corrected. A line too long for its room goes on in further rows,
  indented behind a thin line that no line of the file has. Its text is that of the file, so a copy is too.
-->
<script lang="ts">
  import type { RuleExampleDto } from "../api/bindings";
  import { t } from "../i18n/i18n.svelte";
  import { icons } from "../icons";

  let { example }: { example: RuleExampleDto } = $props();

  const id = $props.id();
  /** The lines of `text`, each with its break and its indentation. */
  const lines = (text: string) => (text.match(/[^\n]*\n|[^\n]+/g) ?? []).map((line) => ({ line, indent: line.search(/[^ ]|$/) }));
</script>

{#snippet code(text: string)}
  <pre lang="en">{#each lines(text) as { line, indent }, at (at)}<span class="line" style:--indent="{indent}ch">{line}</span>{/each}</pre>
{/snippet}

<div class="examples" role="group" aria-labelledby={id}>
  <div class="sub" {id}>{t("settings-rule-example")}</div>
  {#if example.corrected === null}
    {@render code(example.found)}
  {:else}
    <div role="group" aria-labelledby="{id}-found">
      <div class="verdict" class:wrong={example.wrong} id="{id}-found">{@html example.wrong ? icons.xCircle : icons.info}{t(example.wrong ? "settings-rule-example-wrong" : "settings-rule-example-reported")}</div>
      {@render code(example.found)}
    </div>
    <div role="group" aria-labelledby="{id}-corrected">
      <div class="verdict right" id="{id}-corrected">{@html icons.checkCircle}{t(example.wrong ? "settings-rule-example-right" : "settings-rule-example-better")}</div>
      {@render code(example.corrected)}
    </div>
  {/if}
</div>

<style>
  .examples {
    margin-top: 10px;
    font-size: var(--size-list);
  }
  .sub {
    font-weight: 600;
    color: var(--text-muted);
  }
  .verdict {
    display: flex;
    align-items: center;
    gap: 5px;
    margin-top: 6px;
    color: var(--text-muted);
  }
  .verdict.wrong {
    color: var(--error-text);
  }
  .verdict.right {
    color: var(--success);
  }
  .verdict :global(svg) {
    flex: none;
    width: 13px;
    height: 13px;
  }
  pre {
    margin: 4px 0 8px;
    padding: 6px 8px;
    border-radius: var(--radius-control);
    background: var(--bg-env);
    color: var(--text);
    font-family: var(--font-mono);
    font-size: var(--size-small);
    line-height: 1.5;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .line {
    --on: calc(var(--indent) + 2ch);
    display: block;
    position: relative;
    padding-left: var(--on);
    text-indent: calc(-1 * var(--on));
  }
  /* Beside the further rows; a line that fits has none, and this no height. */
  .line::before {
    content: "";
    position: absolute;
    left: calc(var(--indent) + 0.75ch);
    top: 1lh;
    bottom: 0;
    border-left: 1px solid var(--border-input);
  }
</style>
