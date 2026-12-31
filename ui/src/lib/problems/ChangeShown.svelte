<!-- What a quick fix changes, as its confirmation and the preview beside a popup show it. -->
<script lang="ts">
  import { changedSpan } from "./changedSpan";
  import type { ChangeRow, QuickFixPreview } from "../api/bindings";
  import { t, worded } from "../i18n/i18n.svelte";
  import Tokens from "../row/Tokens.svelte";
  import Note from "../shell/Note.svelte";

  let { preview }: { preview: QuickFixPreview } = $props();
  function text(row: ChangeRow) {
    return row.tokens.map((token) => token.type === "Space" ? " " : token.text).join("");
  }
</script>

{#snippet line(row: ChangeRow, cls: string, sign: string, other?: ChangeRow)}
  <div class="line {cls}"><span class="sign">{sign}</span><span class="what" style:padding-left="{row.depth * 16}px"><Tokens tokens={row.tokens} change={other?.depth === row.depth ? changedSpan(text(row), text(other)) : null} /></span></div>
{/snippet}

{#each preview.removed as row, i (i)}{@render line(row, "rm", "−", preview.added[i])}{/each}
{#each preview.added as row, i (i)}{@render line(row, "ad", "+", preview.removed[i])}{/each}
{#if preview.other.length > 0}
  <ul class="other">
    {#each preview.other as line, i (i)}<li>{worded(line)}</li>{/each}
  </ul>
{/if}
{#if preview.removed.length === 0 && preview.added.length === 0 && preview.other.length === 0}
  <div class="note">{t("fix-no-axioms")}</div>
{/if}
{#each preview.warnings as warning, i (i)}<Note kind="warn"><span>{worded(warning)}</span></Note>{/each}

<style>
  .line {
    display: flex;
    gap: 8px;
    padding: 2px 8px;
    border-radius: var(--radius-control);
    font-family: var(--font-mono);
  }
  .what {
    min-width: 0;
  }
  .rm :global(mark.hit), .ad :global(mark.hit) {
    background: color-mix(in srgb, currentColor 17%, transparent);
    box-shadow: none;
    text-decoration: underline;
  }
  .rm {
    background: var(--bg-removed);
    box-shadow: inset 3px 0 0 var(--diff-removed);
  }
  .ad {
    background: var(--bg-added);
    box-shadow: inset 3px 0 0 var(--diff-added);
  }
  .sign {
    flex: none;
    width: 1ch;
    font-weight: 700;
  }
  .rm .sign {
    color: var(--diff-removed);
  }
  .ad .sign {
    color: var(--diff-added);
  }
  .other {
    margin: 4px 0 0;
    padding-left: 18px;
    color: var(--text-soft);
  }
  .note {
    color: var(--text-muted);
  }
</style>
