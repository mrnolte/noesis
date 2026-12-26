<!--
  The language targets: a row for each ontology of the project with those of the ontology and of its imports closure,
  each a button that opens their choice. Entries of files the project does not have follow below, to be removed; so
  can be those of loaded ontologies outside the project folder, which have no others.
-->
<script lang="ts">
  import { tick } from "svelte";
  import type { TargetSide } from "../api/bindings";
  import { oneOf, t } from "../i18n/i18n.svelte";
  import TagPill from "../row/TagPill.svelte";
  import TargetPopup from "../row/TargetPopup.svelte";
  import type { SettingsDraft } from "./draft.svelte";
  import Note from "../shell/Note.svelte";
  import Prose from "./Prose.svelte";
  import { SIDES, sideTitle, TARGETS, targetsWords } from "./targets";

  let {
    draft,
    documents,
    disabled,
    labelledby,
    describedby,
  }: {
    draft: SettingsDraft;
    /** The files of the project's own ontologies, as the settings name them. */
    documents: string[];
    disabled: boolean;
    labelledby: string;
    describedby: string;
  } = $props();

  /** The files of entries that name none of the project. */
  const gone = $derived(draft.targetFiles().filter((file) => !documents.includes(file) && draft.problemsOf(TARGETS, file).some(({ side }) => side === null)));
  /** The project's own ontologies, then others it has loaded. */
  const files = $derived([...documents, ...draft.targetFiles().filter((file) => !documents.includes(file) && !gone.includes(file))]);
  let editing = $state.raw<{ file: string; side: TargetSide; anchor: HTMLElement } | null>(null);

  let root: HTMLElement | undefined = $state();
  /** Does what a button says. The button goes with it, so the focus moves to its row; to the next one if that goes too,
   *  else to the one before. */
  async function act(event: MouseEvent, what: () => void) {
    const rows = [...(root?.querySelectorAll<HTMLElement>("[data-entry]") ?? [])];
    const at = rows.findIndex((row) => row.contains(event.currentTarget as HTMLElement));
    what();
    await tick();
    const near = [...rows.slice(at), ...rows.slice(0, at).reverse()].filter((row) => row.isConnected);
    const control = near.flatMap((row) => row.querySelector<HTMLElement>("button:not(:disabled)") ?? [])[0];
    (control ?? root?.closest<HTMLElement>("[role=dialog]"))?.focus();
  }
</script>

{#snippet remove(file: string)}
  <button type="button" class="act" aria-label={t("list-remove-named", { entry: file })} onclick={(e) => act(e, () => draft.setEntry(TARGETS, "Project", file, null))}>{t("list-remove")}</button>
{/snippet}

{#snippet notes(file: string)}
  {@const outside = draft.isOutside(file)}
  {#each draft.problemsOf(TARGETS, file) as { side, message }, at (at)}
    <Note kind="error">
      <Prose text={t("settings-wrong-project", { why: draft.named(message) })} />
      {#if disabled || outside}{:else if side}<button type="button" class="act" aria-label={t("settings-target-reset-named", { side: sideTitle(side), entry: file })} onclick={(e) => act(e, () => draft.setTargets(file, side, []))}>{t("settings-reset")}</button>
      {:else}{@render remove(file)}{/if}
    </Note>
  {/each}
  {#if outside && draft.resettable(TARGETS, "Project", file)}
    <Note><span>{t("settings-target-outside")}</span>{#if !disabled}{@render remove(file)}{/if}</Note>
  {/if}
  {#if !disabled && draft.changedElsewhere(TARGETS, "Project", file)}
    <Note kind="warn" icon={false}>
      <span>{t("settings-elsewhere", { value: targetsWords(draft.saved(TARGETS, "Project", file)) })}</span>
      <button type="button" class="act" onclick={(e) => act(e, () => draft.discard(TARGETS, "Project", file))}>{t("settings-take-over")}</button>
    </Note>
  {/if}
{/snippet}

<div class="targets" bind:this={root}>
  {#if files.length > 0}
    <table aria-labelledby={labelledby} aria-describedby={describedby}>
      <thead>
        <tr>
          <th scope="col">{t("settings-target-file")}</th>
          {#each SIDES as side (side)}<th scope="col">{sideTitle(side)}</th>{/each}
        </tr>
      </thead>
      {#each files as file (file)}
        {@const targets = draft.targetsOf(file)}
        {@const told = draft.isOutside(file) || draft.problemsOf(TARGETS, file).length > 0 || draft.changedElsewhere(TARGETS, "Project", file)}
        <tbody data-entry={file}>
          <tr>
            <th scope="row">{file}</th>
            {#each SIDES as side (side)}
              {@const text = targets[side].join(", ")}
              <td>
                <TagPill
                  text={text || t("language-targets-none")}
                  none={text === ""}
                  open={editing?.file === file && editing.side === side}
                  disabled={disabled || draft.isOutside(file)}
                  title={t("language-targets-tip", { side: oneOf(side) })}
                  label={`${t("language-targets-of-named", { side: oneOf(side), name: file })}: ${text || t("language-targets-none")}`}
                  onclick={(e) => (editing = { file, side, anchor: e.currentTarget as HTMLElement })}
                />
              </td>
            {/each}
          </tr>
          {#if told}<tr><td class="notes" colspan="3">{@render notes(file)}</td></tr>{/if}
        </tbody>
      {/each}
    </table>
  {:else if gone.length === 0}
    <div class="none">{t("list-none")}</div>
  {/if}
  {#each gone as file (file)}
    <div class="gone" data-entry={file}>
      <div><code>{file}</code> <span class="is">{targetsWords(draft.own(TARGETS, "Project", file))}</span></div>
      <div class="notes">{@render notes(file)}</div>
    </div>
  {/each}
</div>
{#if editing}
  {@const { file, side, anchor } = editing}
  {#key editing}
    <TargetPopup
      heading={t("language-targets-of", { side: oneOf(side) })}
      current={draft.targetsOf(file)[side]}
      {anchor}
      onapply={async (targets) => {
        draft.setTargets(file, side, targets);
        return null;
      }}
      onclose={() => (editing = null)}
    />
  {/key}
{/if}

<style>
  .targets {
    margin: 2px 0 6px;
  }
  table {
    width: 100%;
    table-layout: fixed;
    border-collapse: collapse;
  }
  th,
  td {
    padding: 3px 8px 3px 0;
    text-align: left;
    vertical-align: baseline;
    font-weight: normal;
  }
  thead th {
    border-bottom: 1px solid var(--border);
    font-size: var(--size-badge);
    color: var(--text-faint);
  }
  thead th:not(:first-child) {
    width: 24%;
  }
  tbody th,
  code {
    font-family: var(--font-mono);
    font-size: var(--size-list);
    overflow-wrap: anywhere;
  }
  .notes {
    padding-top: 0;
    font-size: var(--size-list);
    line-height: 1.4;
  }
  .gone {
    padding: 6px 0 2px;
  }
  .is,
  .none {
    font-size: var(--size-list);
    color: var(--text-faint);
  }
</style>
