<!--
  View toolbar: the active axiom filter, problem navigation and folding actions.
  ViewTab positions it above the scrolling content; its own background covers rows passing underneath.
-->
<script lang="ts">
  import { icons } from "../icons";
  import FilterChip from "../shell/FilterChip.svelte";
  import ProblemPills from "../problems/ProblemPills.svelte";
  import type { TabProblems } from "../problems/problems.svelte";
  import { everything, filters, scopeLabel } from "../shell/scope";
  import type { Tab, Workspace } from "../shell/workspace.svelte";
  import { t } from "../i18n/i18n.svelte";

  let {
    ws,
    tab,
    hidden = 0,
    problems,
    onjump,
    onstep,
  }: { ws: Workspace; tab: Tab; hidden?: number; problems: TabProblems; onjump: (id: string) => void; onstep: (forward: boolean) => void } = $props();

  /** The filter of the axioms, while it leaves some out: what it shows and how many it hides. */
  const setting = $derived(ws.axiomsScope(tab.id));
  const filtered = $derived(tab.target.type === "entity" && filters(setting));
  const label = $derived(scopeLabel(setting, (doc) => ws.ontologyName(doc)));
</script>

<div class="tools" role="toolbar" aria-label={t("view-tools")}>
  {#if filtered}
    <FilterChip
      {label}
      detail={hidden > 0 ? t("hidden-count", { count: hidden }) : ""}
      title={hidden > 0 ? t("view-only-held-hidden", { name: label, count: hidden }) : t("view-only-held", { name: label })}
      entries={ws.axiomFilterMenu(tab.id)}
      onclear={() => ws.setTabScope(tab.id, everything())}
    />
  {/if}
  <ProblemPills {problems} {onjump} {onstep} leads={ws.openTool !== null}
    onopen={(ids) => (ws.openTool ? ws.showCountedProblems(ids, tab.title) : onjump(ids[0]))} />
  <span class="part" role="group" aria-label={t("view-folding")}>
    <button type="button" class="ib sm" title={t("action-expand-all")} aria-label={t("action-expand-all")} onclick={() => ws.views.get(tab.id)?.foldAll(true)}
      >{@html icons.expandAll}</button
    >
    <button type="button" class="ib sm" title={t("action-collapse-all")} aria-label={t("action-collapse-all")} onclick={() => ws.views.get(tab.id)?.foldAll(false)}
      >{@html icons.collapseAll}</button
    >
  </span>
</div>

<style>
  .tools {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 2px;
    border-radius: var(--radius-control);
    background: var(--bg-editor);
  }
  .part {
    display: inline-flex;
    align-items: center;
    gap: 2px;
  }
</style>
