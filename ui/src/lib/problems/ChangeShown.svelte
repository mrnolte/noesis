<!-- What a quick fix changes, as its confirmation and the preview beside a popup show it. -->
<script lang="ts">
  import { changedSpans, pairs } from "./changedSpan";
  import type { ChangeRow, QuickFixPreview } from "../api/bindings";
  import { t, worded } from "../i18n/i18n.svelte";
  import { shownToken } from "../names.svelte";
  import Tokens from "../row/Tokens.svelte";
  import type { Range } from "../tools/hit";
  import Note from "../shell/Note.svelte";

  let { preview }: { preview: QuickFixPreview } = $props();
  function text(row: ChangeRow) {
    return row.tokens.map((token) => token.type === "Space" ? " " : shownToken(token)).join("");
  }
  const lines = (rows: ChangeRow[]) => rows.map((row) => ({ text: text(row), depth: row.depth }));
  const removed = $derived(lines(preview.removed));
  const added = $derived(lines(preview.added));
  const paired = $derived(pairs(removed, added));
  /** What changed in each line, against the one it became or was. */
  const inRemoved = $derived(new Map(paired.map(([i, j]) => [i, changedSpans(removed[i].text, added[j].text)])));
  const inAdded = $derived(new Map(paired.map(([i, j]) => [j, changedSpans(added[j].text, removed[i].text)])));
</script>

{#snippet line(row: ChangeRow, cls: string, sign: string, changed: Range[] = [])}
  <div class="line {cls}"><span class="sign">{sign}</span><span class="what" style:padding-left="{row.depth * 16}px"><Tokens tokens={row.tokens} {changed} /></span></div>
{/snippet}

{#each preview.removed as row, i (i)}{@render line(row, "rm", "−", inRemoved.get(i))}{/each}
{#each preview.added as row, i (i)}{@render line(row, "ad", "+", inAdded.get(i))}{/each}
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
  /* The ground of the editor: the colors of the text are only just readable on that of the line, and no tint of the
     text itself may go below it. */
  .rm :global(mark.hit),
  .ad :global(mark.hit) {
    background: var(--bg-editor);
    box-shadow: none;
    text-decoration: underline 2px;
  }
  .rm :global(mark.hit) {
    text-decoration-color: var(--diff-removed);
  }
  .ad :global(mark.hit) {
    text-decoration-color: var(--diff-added);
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
    overflow-wrap: anywhere;
  }
  .note {
    color: var(--text-muted);
  }
</style>
