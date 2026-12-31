<!-- Editable IRI with copy and optional pin controls. The flat variant is the floating, truncated header; imported entities retain their provenance tag. -->
<script lang="ts">
  import { onDestroy } from "svelte";
  import { CopiedMark } from "./copied.svelte";
  import LockMark from "./LockMark.svelte";
  import type { FieldText } from "../view/context";
  import { icons } from "../icons";
  import FieldBox from "./FieldBox.svelte";
  import { classes, ids, type Mark } from "../problems/anchors";
  import { t } from "../i18n/i18n.svelte";

  let {
    label,
    value,
    editable,
    entity = false,
    pinned = null,
    flat = false,
    onpin,
    onopen,
    editing = $bindable(false),
    imported = null,
    mark = null,
  }: {
    label: string;
    value: string | null;
    editable: boolean;
    /** The IRI of an entity: Ctrl/Cmd+click opens its tab, the popup shows it. */
    entity?: boolean;
    /** Whether the line stays at the top; `null` has no pin. */
    pinned?: boolean | null;
    /** On one line, as above the content. */
    flat?: boolean;
    onpin?: (on: boolean) => void;
    /** The field opens: what its text is for; without it the line is not edited. */
    onopen?: () => FieldText;
    editing?: boolean;
    /** The read-only ontology an entity comes from: lock and ontology tag at the right. */
    imported?: { doc: number; name: string; title: string; tag: string } | null;
    /** The problems at this IRI. */
    mark?: Mark | null;
  } = $props();

  const copied = new CopiedMark();
  onDestroy(() => copied.stop());
  /** One button is 22 px, 1 px between them. */
  const toolsWidth = $derived((value ? 23 : 0) + (pinned !== null ? 23 : 0));

  function copy() {
    if (value) void copied.copy(value);
  }
</script>

<div class="iri" class:flat>
  {#if !flat}<span class="lbl">{label}</span>{/if}
  <FieldBox
    text={value ?? ""}
    {editable}
    mono
    wide
    {label}
    placeholder={t("none")}
    {toolsWidth}
    bind:editing
    onopen={onopen ?? (() => ({ doc: null, commit: async () => null }))}
  >
    {#snippet display()}
      {#if value}<span class="ref k-Iri {classes(mark)}" data-ref={entity ? value : undefined} data-href={value} data-problems={ids(mark)}>{value}</span>{:else}<span class="faint">{t("none")}</span>{/if}
    {/snippet}
    {#snippet tools()}
      {#if value}
        <button type="button" class="ib sm" title={copied.shown ? t("copied") : t("copy-something", { what: label })} aria-label={t("copy-something", { what: label })} onclick={copy}>{@html copied.shown ? icons.check : icons.copy}</button>
      {/if}
      {#if pinned !== null}
        <button
          type="button"
          class="ib sm"
          class:on={pinned}
          class:keep={pinned}
          aria-pressed={pinned}
          title={pinned ? t("iri-unpin-tip") : t("iri-pin-tip")}
          aria-label={t("iri-pin", { what: label })}
          onclick={() => onpin?.(!pinned)}>{@html icons.pin}</button
        >
      {/if}
    {/snippet}
  </FieldBox>
  {#if imported}
    <span class="imp" title={t("iri-imported", { file: imported.title })}>
      <LockMark doc={imported.doc} />
      <span class="ont {imported.tag} ref" data-doc={imported.doc}><span class="od"></span>{imported.name}</span>
    </span>
  {/if}
</div>

<style>
  .iri {
    display: grid;
    grid-template-columns: 104px minmax(0, 1fr) auto;
    column-gap: 8px;
    align-items: start;
    padding: 3px 0;
    line-height: var(--row-line);
  }
  /* In a narrow view the label stands above, and the IRI has the whole width. */
  :global(.narrow) .iri:not(.flat) {
    grid-template-columns: minmax(0, 1fr) auto;
    row-gap: 3px;
  }
  :global(.narrow) .iri:not(.flat) .lbl {
    grid-column: 1 / -1;
  }
  /* `--iri-tools-right`: how far before the end of the line its buttons stand, where they are in the bar above the
     content as well. Only the first row of the IRI leaves them room. */
  .iri:not(.flat) :global(.fbw .fb) {
    padding-right: 6px;
  }
  .iri:not(.flat) :global(.fb:not(.ed:empty)::before) {
    content: "";
    float: right;
    width: calc(var(--tools) + var(--iri-tools-right, 0px));
    height: 1lh;
  }
  .lbl {
    color: var(--text-muted);
    font-size: var(--size-mono);
    white-space: nowrap;
  }
  .imp {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    min-height: 22px;
    padding-left: 6px;
  }
  .lock {
    display: inline-flex;
    color: var(--text-faint);
  }
  .lock :global(svg) {
    width: 12px;
    height: 12px;
  }
  .flat {
    --iri-tools-right: 0px;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    padding: 0;
  }
  .flat .imp {
    min-height: 0;
  }
  .flat .imp :global(.ont) {
    white-space: nowrap;
  }
  .faint {
    color: var(--text-faint);
  }
  .flat :global(.fbw),
  .flat :global(.fb) {
    display: block;
    min-width: 0;
  }
  .flat :global(.fb) {
    white-space: nowrap;
    overflow: hidden;
    overflow-wrap: normal;
    text-overflow: ellipsis;
  }
  .flat :global(.fb .ref) {
    white-space: inherit;
  }
</style>
