<!--
  Shared content for reference and list-side popups.
  Renders entity/resource, planned entity, document, namespace and import answers.
  Annotations group by property and value type; eight or more values show seven and “+n More”.
-->
<script lang="ts">
  import OriginLine from "../row/OriginLine.svelte";
  import { originOf } from "../row/resolution";
  import RichText from "../row/RichText.svelte";
  import Tokens from "../row/Tokens.svelte";
  import { badgeLetter, kindLabel } from "../kinds";
  import { nameSource, shownName } from "../view/model";
  import type { PathStep, ReferenceAnnotation } from "../api/bindings";
  import type { Answer } from "./answers";
  import { annotationLines, MANY } from "./layout";
  import { icons } from "../icons";
  import { t, worded } from "../i18n/i18n.svelte";

  let { answer, tagClass, onrefresh, refreshing = false }: { answer: Answer; tagClass: (doc: number) => string; onrefresh?: (address: string) => void; refreshing?: boolean } = $props();

  /** The lines whose values all show. */
  let all: Set<string> = $state(new Set());
</script>

{#snippet annotations(list: ReferenceAnnotation[])}
  <div class="pop-lines">
    {#each annotationLines(list) as line (line.key)}
      {@const cut = line.values.length >= MANY && !all.has(line.key)}
      {@const values = cut ? line.values.slice(0, MANY - 1) : line.values}
      <div class="pl">
        <span class="pk">{line.property}{line.type ? ` ${line.type}` : ""}</span>
        <span class="pv" class:joined={values.length > 1}
          >{#each values as value, i (i)}{#if i > 0}<span class="sep">{" · "}</span>{/if}<RichText text={value} />{/each}{#if cut}<button
              class="more"
              type="button"
              onclick={() => (all = new Set([...all, line.key]))}>{t("popup-more", { count: line.values.length - values.length })}</button
            >{/if}</span
        >
      </div>
    {/each}
  </div>
{/snippet}

{#snippet importPaths(paths: PathStep[][], one: string, many: string)}
  <div class="pl">
    <span class="pk">{paths.length === 1 ? one : `${paths.length} ${many}`}</span>
    <!-- Every ontology on a path is a reference. -->
    {#each paths as path, i (i)}
      <span class="pv mono path"
        >{#each path as step, j (j)}{#if j > 0}{" › "}{/if}<span
            class="ref"
            data-doc={step.doc ?? undefined}
            data-href={step.doc === null ? step.iri : undefined}>{step.name}</span
          >{/each}</span
      >
    {/each}
  </div>
{/snippet}

{#if answer.type === "none"}
  <!-- Only the problem area above. -->
{:else if answer.type === "entity"}
  {@const view = answer.view}
  {@const kind = view.kinds[0] ?? "Iri"}
  <div class="pop-h">
    <span class="kb kb-{kind}" title={view.kinds.length === 0 ? t("iri") : view.kinds.map(kindLabel).join(" · ")}>{badgeLetter(kind)}</span>
    <span class="pop-name k-{kind} ref" data-href={view.iri} title={`${view.name}\n${nameSource(view.shown)}`}>{shownName(view)}</span>
    {#if view.declared_in}
      <span class="ont {tagClass(view.declared_in.id)} ref" data-doc={view.declared_in.id}
        ><span class="od"></span>{view.declared_in.name}</span
      >
    {/if}
  </div>
  <span class="pop-iri"><span class="ref pop-self" data-href={view.iri}>{view.iri}</span></span>
  {#if view.imported_from}
    <div class="pop-flag">{t("popup-imported", { file: view.imported_from.title })}</div>
  {/if}
  {#if view.deprecated}
    <div class="pop-flag warn">{t("popup-deprecated")}</div>
  {/if}
  {#if view.paths.length > 0}
    <div class="pop-lines">{@render importPaths(view.paths, t("column-imported-via"), t("column-imported-via"))}</div>
  {/if}
  {#if view.kinds.length === 0}
    <div class="pop-flag">{t("popup-resource")}</div>
    <div class="pop-lines">
      <div class="pl"><span class="pk">{t("namespace")}</span><span class="pv mono">{view.namespace}</span></div>
    </div>
  {/if}
  {#if view.annotations.length > 0}
    {@render annotations(view.annotations)}
  {/if}
  {#if view.kinds.length > 0}
    <div class="pop-lines">
      {#if view.axioms.length > 0}
        <div class="pl">
          <span class="pk">{t("popup-axioms")}</span>
          {#each view.axioms as axiom, i (i)}
            <span class="pv mono"><span class="grp">{worded(axiom.group)}</span> <Tokens tokens={axiom.tokens} /></span>
          {/each}
          {#if view.more_axioms > 0}<span class="pv faint">+{view.more_axioms}</span>{/if}
        </div>
      {/if}
      <div class="pl"><span class="pk">{t("popup-usages")}</span><span class="pv">{view.usages}</span></div>
    </div>
  {/if}
{:else if answer.type === "planned"}
  <!-- An entity that „New Entity“ would make: from the preview, no links. -->
  {@const entity = answer.entity}
  <div class="pop-h">
    <span class="kb kb-{entity.kind}" title={kindLabel(entity.kind)}>{badgeLetter(entity.kind)}</span>
    <span class="pop-name k-{entity.kind}">{entity.name}</span>
    {#if entity.doc}<span class="ont {tagClass(entity.doc.id)}"><span class="od"></span>{entity.doc.name}</span>{/if}
  </div>
  <span class="pop-iri">{entity.iri}</span>
  <div class="pop-flag">{entity.doc ? t("popup-will-be-created-in", { name: entity.doc.name }) : t("popup-will-be-created")}</div>
  {#if entity.axioms.length > 0}
    <div class="pop-lines">
      <div class="pl">
        <span class="pk">{t("popup-axioms")}</span>
        {#each entity.axioms as tokens, i (i)}
          <span class="pv mono"><Tokens {tokens} /></span>
        {/each}
      </div>
    </div>
  {/if}
{:else if answer.type === "doc"}
  {@const view = answer.view}
  <div class="pop-h">
    <span class="kb kb-Ontology" title={t("popup-ontology", { format: view.format })}></span>
    <span class="pop-name ref" data-doc={view.doc.id}>{view.title ?? view.doc.name}</span>
  </div>
  {#if view.ontology_iri}<span class="pop-iri"><span class="ref pop-self" data-href={view.ontology_iri}>{view.ontology_iri}</span></span>{/if}
  {#if !view.doc.editable}<div class="pop-flag">{t("read-only")}</div>{/if}
  <div class="pop-lines">
    {#if view.version_iri}
      <div class="pl"><span class="pk">{t("version-iri")}</span><span class="pv mono"><span class="ref" data-href={view.version_iri}>{view.version_iri}</span></span></div>
    {/if}
    <!-- Where it comes from, as one sentence with the file below. -->
    <div class="pl"><OriginLine origin={originOf(view.source, view.cached_ms, view.doc.path)} />
      {#if onrefresh && view.source?.type === "Web" && view.cached_ms !== null}
        {@const address = view.source.address}<button type="button" class="ib sm" disabled={refreshing} aria-label={t("refresh-something", { name: address })} title={t("refresh-web")} onclick={() => onrefresh?.(address)}>{@html icons.refresh}</button>
      {/if}
    </div>
  </div>
  {#if view.annotations.length > 0}
    {@render annotations(view.annotations)}
  {/if}
{:else if answer.type === "namespace"}
  {@const view = answer.view}
  <div class="pop-h">
    <span class="kb kb-Iri" title={t("namespace")}>#</span>
    <span class="pop-name ref" data-href={view.namespace}>{view.prefixes.map((p) => `${p}:`).join(" ") || t("namespace")}</span>
    <span class="ont {tagClass(view.doc.id)}"><span class="od"></span>{view.doc.name}</span>
  </div>
  <span class="pop-iri"><span class="ref pop-self" data-href={view.namespace}>{view.namespace}</span></span>
  <div class="pop-lines">
    <div class="pl">
      <span class="pk">{t("popup-usages")}</span><span class="pv">{t("popup-iris-of", { count: view.usages, name: view.doc.name })}</span>
    </div>
  </div>
{:else}
  {@const view = answer.view}
  <div class="pop-h">
    <span class="kb kb-Ontology" title={t("section-import")}></span>
    <span class="pop-name ref" data-doc={view.doc?.id} data-href={view.doc ? undefined : view.iri}>{view.info.title ?? view.doc?.name ?? view.iri}</span>
    {#if view.doc}<span class="ont {tagClass(view.doc.id)}"><span class="od"></span>{view.doc.name}</span>{/if}
  </div>
  <span class="pop-iri"><span class="ref pop-self" data-href={view.iri}>{view.iri}</span></span>
  {#if view.cycle}<div class="pop-flag warn">{t("popup-import-cycle")}</div>{/if}
  <div class="pop-lines">
    <div class="pl"><OriginLine origin={originOf(view.source, view.info.cached_ms, null, view.info.reason && worded(view.info.reason))} />
      {#if onrefresh && view.source.type === "Web" && view.info.cached_ms !== null}
        {@const address = view.source.address}<button type="button" class="ib sm" disabled={refreshing} aria-label={t("refresh-something", { name: view.iri })} title={t("refresh-web")} onclick={() => onrefresh?.(address)}>{@html icons.refresh}</button>
      {/if}
    </div>
    {@render importPaths(view.paths, t("popup-import-path"), t("popup-import-paths"))}
  </div>
{/if}

<style>
  .pop-h {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 9px 10px 2px 12px;
  }
  .pop-h .ont {
    margin-left: auto;
  }
  .pop-name {
    font-family: var(--font-mono);
    font-weight: 600;
    font-size: var(--size-ui);
    overflow-wrap: anywhere;
  }
  .pop-iri {
    display: block;
    padding: 0 12px 8px 36px;
    color: var(--link);
    font-family: var(--font-mono);
    font-size: var(--size-small);
    overflow-wrap: anywhere;
  }
  .pop-flag {
    display: flex;
    margin: 0 12px 8px;
    padding: 5px 8px;
    border-radius: var(--radius-control);
    font-size: var(--size-list);
    background: var(--bg-info);
    color: var(--info-text);
  }
  .pop-flag.warn {
    background: var(--bg-warning);
    color: var(--warning);
  }
  .pop-lines {
    padding: 6px 12px 8px;
    border-top: 1px solid var(--separator);
  }
  .pl {
    padding: 3px 0;
  }
  .pk {
    display: block;
    font-family: var(--font-mono);
    font-size: var(--size-badge);
    color: var(--text-faint);
    line-height: 15px;
  }
  .pv {
    display: block;
    overflow-wrap: anywhere;
  }
  /* Several values in one line: each runs on after the one before. */
  .pv.joined :global(.rt),
  .pv.joined :global(.blk) {
    display: inline;
  }
  .sep {
    color: var(--text-faint);
  }
  .more {
    margin-left: 6px;
    padding: 0;
    border: 0;
    background: none;
    font: inherit;
    font-size: var(--size-small);
    color: var(--link);
    cursor: pointer;
  }
  .more:hover {
    text-decoration: underline;
  }
  .pv.mono {
    font-family: var(--font-mono);
    font-size: var(--size-small);
  }
  .grp {
    color: var(--text-faint);
    font-family: var(--font-ui, inherit);
    font-size: var(--size-badge);
  }
  .faint {
    color: var(--text-faint);
  }
</style>
