<!-- Ontology and closure figures retain the previous value while the core computes. LanguageChanged requests fresh figures; names and profiles open explanations, target pills open TargetPopup. -->
<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import type { LanguageDto, LanguageFigures, Message, TargetDto } from "../api/bindings";
  import { commands } from "../api/bindings";
  import { call, messageOf } from "../api/core";
  import { Requests } from "../async/requests";
  import { tab } from "../view/context";
  import ProgressBar from "../shell/ProgressBar.svelte";
  import { motion } from "../shell/tabbar";
  import Warning from "./icons/Warning.svelte";
  import DlName from "./DlName.svelte";
  import TagPill from "./TagPill.svelte";
  import TargetPopup from "./TargetPopup.svelte";
  import { PROFILE_TITLES, targetsText, writeTargets } from "./targets";
  import { msg, oneOf, t, worded } from "../i18n/i18n.svelte";

  const ctx = tab();
  const doc = $derived(ctx.doc);
  /** The last answer with the document it is about: that of another document is none. */
  let answer = $state.raw<{ doc: number; language: LanguageDto } | null>(null);
  const language = $derived(answer !== null && answer.doc === doc ? answer.language : null);
  const loads = new Requests();
  onDestroy(() => loads.end());

  async function load() {
    const asked = doc;
    if (asked === null) return;
    const ticket = loads.next();
    try {
      const got = await call(commands.ontologyLanguage(asked));
      if (ticket.current) answer = { doc: asked, language: got };
    } catch (err) {
      // A document that is gone or a project that closed: nothing to show, the view goes too.
      if (ticket.current) answer = null;
      console.debug("expressivity", err);
    }
  }

  // Again for each revision the view shows; the core answers at once, with the older value while it computes.
  $effect(() => {
    void ctx.revision();
    void doc;
    void load();
  });

  onMount(() =>
    ctx.ws.onLanguage((changed) => {
      if (changed === doc) void load();
    }),
  );

  type Column = {
    label: string;
    side: "Ontology" | "Closure";
    figures: LanguageFigures | null;
    incomplete: boolean;
    targets: TargetDto[];
  };
  const columns = $derived<Column[]>([
    { label: t("kind-ontology"), side: "Ontology", figures: language?.document ?? null, incomplete: false, targets: language?.document_targets ?? [] },
    {
      label: t("language-closure"),
      side: "Closure",
      figures: language?.closure ?? null,
      incomplete: language?.incomplete ?? false,
      targets: language?.closure_targets ?? [],
    },
  ]);

  /** The document and side whose target popup is open, with the pill it hangs on; it ends with its document. */
  let editing = $state.raw<{ doc: number; side: Column["side"]; anchor: HTMLElement } | null>(null);
  const canEdit = $derived(language?.target_unavailable === null);
  const edited = $derived(editing !== null && canEdit && editing.doc === doc ? editing : null);
  let refused = $state.raw<Message | null>(null);

  function explain(side: "Ontology" | "Closure", focus: string | null) {
    if (doc !== null) ctx.ws.explainLanguage(doc, side, focus);
  }

  async function setTargets(of: number, side: Column["side"], targets: string[], expected: string[]): Promise<string[] | null> {
    try {
      const found = await writeTargets(of, side, targets, expected);
      refused = null;
      void load();
      return found;
    } catch (err) {
      refused = messageOf(err);
      return null;
    }
  }

  /** A description logic name among the targets is exceeded: the name shows in the warning color. */
  const nameExceeded = (column: Column) => column.targets.some((t) => !(t.text in PROFILE_TITLES) && t.exceeded === true);
  const exceeded = (column: Column) => column.targets.filter((t) => t.exceeded === true).map((t) => t.text);

  function copyPlain(event: ClipboardEvent, plain: string) {
    if (!event.clipboardData) return;
    event.clipboardData.setData("text/plain", plain);
    event.preventDefault();
  }
</script>

<div class="lang">
  <!-- The figures from before stay; a bar says that they are computed again. Without any, their bones say it. -->
  {#if language?.pending && (language.document || language.closure)}
    <div class="chk"><ProgressBar value={null} label={t("computing")} track={false} /></div>
  {/if}
  <div class="cts" role="table" aria-label={t("language-figures")}>
    <div class="cts" role="row">
      <span role="cell"></span>
      {#each columns as column (column.label)}
        <span class="h" role="columnheader">{column.label}</span>
      {/each}
    </div>

    <div class="cts" role="row">
      <span class="k" role="rowheader">{t("language-dl")}</span>
      {#each columns as column (column.label)}
        <span class="v" role="cell">
          {#if column.figures}
            {@const plain = column.figures.expressivity}
            <button
              type="button"
              class="lk dl"
              class:exceeded={nameExceeded(column)}
              title={t("language-dl-tip", { name: plain })}
              aria-label={plain}
              oncopy={(e) => copyPlain(e, plain)}
              onclick={() => explain(column.side, null)}><DlName name={plain} /></button
            >
            {#if column.incomplete}
              <span class="bad" role="img" aria-label={t("language-incomplete")} title={t("language-incomplete-tip")}><Warning /></span>
            {/if}
          {:else}
            <span class="bone" class:still={motion() === 0} aria-busy="true" role="img" aria-label={t("computing")}></span>
          {/if}
        </span>
      {/each}
    </div>

    <div class="cts" role="row">
      <span class="k" role="rowheader">{t("language-profiles")}</span>
      {#each columns as column (column.label)}
        <span class="v" role="cell">
          {#if column.figures}
            {#each column.figures.profiles as profile (profile)}
              <button type="button" class="lk chip" title={t("language-met-tip", { name: PROFILE_TITLES[profile] })} onclick={() => explain(column.side, profile)}
                >{profile}</button
              >
            {:else}
              <button
                type="button"
                class="lk none"
                title={t("language-none-tip")}
                onclick={() => explain(column.side, "DL")}>{t("none")}</button
              >
            {/each}
          {:else}
            <span class="bone" class:still={motion() === 0} aria-busy="true" role="img" aria-label={t("computing")}></span>
          {/if}
        </span>
      {/each}
    </div>

    <div class="cts" role="row">
      <span class="k" role="rowheader">{t("language-targets")}</span>
      {#each columns as column (column.label)}
        {@const beyond = exceeded(column)}
        {@const text = targetsText(column.targets)}
        <span class="v" role="cell">
          {#if beyond.length > 0}
            <span class="bad" role="img" aria-label={t("language-beyond", { name: beyond.join(', ') })} title={t("language-beyond-tip", { name: beyond.join(', ') })}
              ><Warning /></span
            >
          {/if}
          <TagPill
            text={text ?? t("language-targets-none")}
            none={text === null}
            open={edited?.side === column.side}
            disabled={!canEdit}
            title={language?.target_unavailable ? worded(language.target_unavailable) : t("language-targets-tip", { side: oneOf(column.side) })}
            label={t("language-targets-are", { side: oneOf(column.side), targets: text ?? msg("none") })}
            onclick={(e) => {
              if (doc !== null && canEdit) editing = { doc, side: column.side, anchor: e.currentTarget as HTMLElement };
            }}
          />
        </span>
      {/each}
    </div>
  </div>
  {#if refused}<span class="refused" role="alert">{worded(refused)}</span>{/if}
</div>
{#if edited}
  {@const of = edited}
  {@const column = columns.find((c) => c.side === of.side) ?? columns[0]}
  <TargetPopup
    heading={t("language-targets-of", { side: oneOf(column.side) })}
    current={column.targets.map((t) => t.text)}
    anchor={of.anchor}
    onapply={(targets, expected) => setTargets(of.doc, of.side, targets, expected)}
    onclose={() => (editing = null)}
  />
{/if}

<style>
  .chk {
    position: absolute;
    top: -1px;
    left: 0;
    right: 0;
    height: 2px;
    overflow: hidden;
  }
  /* The table and its rows for screen readers; the grid around them places the cells. */
  .cts {
    display: contents;
  }
  .lang {
    position: relative;
    grid-column: 1 / -1;
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) minmax(0, 1fr);
    gap: 4px 12px;
    align-items: center;
    margin-top: 6px;
    padding-top: 8px;
    border-top: 1px solid var(--border);
  }
  .h {
    color: var(--text-muted);
    font-size: var(--size-badge);
    text-align: right;
  }
  .k {
    color: var(--text-muted);
  }
  .v {
    display: flex;
    justify-content: flex-end;
    align-items: center;
    flex-wrap: wrap;
    gap: 4px;
    min-height: 18px;
  }
  button.lk {
    border: 0;
    background: none;
    padding: 0;
    color: inherit;
    font: inherit;
    cursor: pointer;
  }
  /* Links as everywhere: underlined and in the link color on hover. */
  .lk:hover {
    text-decoration: underline;
    text-underline-offset: 3px;
    color: var(--link-hover);
  }
  .dl.exceeded {
    color: var(--warning-text);
  }
  .refused {
    grid-column: 1 / -1;
    color: var(--error-text);
    font-size: var(--size-small);
  }
  .bad {
    display: inline-flex;
    width: 13px;
    height: 13px;
    color: var(--warning);
  }
  button.chip {
    padding: 0 6px;
    border-radius: var(--radius-popup);
    background: var(--bg-control);
    font-family: var(--font-mono);
    font-size: var(--size-badge);
    line-height: 16px;
  }
  .none {
    color: var(--text-faint);
    font-size: var(--size-list);
  }
  .bone {
    width: 64px;
    height: 12px;
  }
</style>
