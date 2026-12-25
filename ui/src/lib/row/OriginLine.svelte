<!-- Core-supplied ontology origin with catalog/file references and full-path copying. The ontology view disables its own file link; displayed paths are project-relative when possible. -->
<script lang="ts">
  import { onDestroy } from "svelte";
  import { CopiedMark } from "./copied.svelte";
  import { icons } from "../icons";
  import { fileName, shownText } from "../paths";
  import type { Origin } from "./resolution";
  import { t } from "../i18n/i18n.svelte";

  let { origin, compact = false, fileLink = true }: { origin: Origin; compact?: boolean; fileLink?: boolean } = $props();

  const copied = new CopiedMark();
  onDestroy(() => copied.stop());
</script>

<div class="org" class:compact>
  <span class="txt" class:bad={origin.reason !== null && origin.file === null}
    >{origin.text}{#if origin.catalog}{" ("}<span class="ref k-File mono" data-file={origin.catalog.path} data-menu="catalog" data-path={origin.catalog.path} data-relative={origin.catalog.relative} title={origin.catalog.path}
        >{fileName(origin.catalog.path)}</span
      >{")"}{/if}</span
  >
  {#if origin.file}
    {@const file = origin.file}
    <span class="file"
      >{#if fileLink}<span class="ref mono" data-file={file.path} data-menu="path" data-path={file.path} data-relative={file.relative} title={t("copy-path-tip", { path: file.path })}
          >{shownText(file)}</span
        >{:else}<span class="mono" data-menu="path" data-path={file.path} data-relative={file.relative} title={file.path}>{shownText(file)}</span>{/if}<button
        type="button"
        class="cp"
        class:done={copied.shown}
        title={copied.shown ? t("copied") : t("action-copy-path")}
        aria-label={t("action-copy-path")}
        onclick={() => void copied.copy(file.path)}>{@html copied.shown ? icons.check : icons.copy}</button
      ></span
    >
  {:else if origin.reason}
    <span class="why">{origin.reason}</span>
  {/if}
</div>

<style>
  .org {
    font-family: var(--font-ui);
    display: flex;
    flex-direction: column;
    gap: 1px;
    font-size: var(--size-list);
    color: var(--text-muted);
    min-width: 0;
  }
  .txt.bad {
    color: var(--warning);
  }
  .file,
  .why {
    overflow-wrap: anywhere;
    font-size: var(--size-small);
  }
  .mono {
    font-family: var(--font-mono);
  }
  /* Copy Path: beside the file, on hover. */
  .cp {
    display: inline-flex;
    vertical-align: -2px;
    margin-left: 4px;
    padding: 1px;
    border: 0;
    border-radius: var(--radius-small);
    background: none;
    color: var(--text-muted);
    cursor: pointer;
    opacity: 0;
    transition: opacity 0.12s ease;
  }
  .cp :global(svg) {
    width: 12px;
    height: 12px;
  }
  .org:hover .cp,
  .cp:focus-visible,
  .cp.done {
    opacity: 1;
  }
  .cp:hover {
    background: var(--hover-tint);
    color: var(--text);
  }
  .why {
    color: var(--text-faint);
  }
</style>
