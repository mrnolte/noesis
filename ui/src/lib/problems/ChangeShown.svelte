<!-- What a quick fix changes, as its confirmation and the preview beside a popup show it. -->
<script lang="ts">
  import type { QuickFixPreview } from "../api/bindings";
  import { t, worded } from "../i18n/i18n.svelte";
  import Tokens from "../row/Tokens.svelte";
  import Note from "../shell/Note.svelte";

  let { preview }: { preview: QuickFixPreview } = $props();
</script>

{#each preview.removed as tokens, i (i)}
  <div class="line rm"><span class="sign">−</span><Tokens {tokens} /></div>
{/each}
{#each preview.added as tokens, i (i)}
  <div class="line ad"><span class="sign">+</span><Tokens {tokens} /></div>
{/each}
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
