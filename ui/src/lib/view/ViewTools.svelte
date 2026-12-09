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

<div class="tools" role="toolbar" aria-label="View Tools">
  {#if filtered}
    <FilterChip
      {label}
      detail={hidden > 0 ? `${hidden} Hidden` : ""}
      title="Only Axioms Held by {label}{hidden > 0 ? ` · ${hidden} Hidden` : ''} · Click to Change"
      entries={ws.axiomFilterMenu(tab.id)}
      onclear={() => ws.setTabScope(tab.id, everything())}
    />
  {/if}
  <ProblemPills {problems} {onjump} {onstep} onmore={() => ws.showProblems()} />
  <span class="part" role="group" aria-label="Folding">
    <button type="button" class="ib sm" title="Expand All" aria-label="Expand All" onclick={() => ws.views.get(tab.id)?.foldAll(true)}
      >{@html icons.expandAll}</button
    >
    <button type="button" class="ib sm" title="Collapse All" aria-label="Collapse All" onclick={() => ws.views.get(tab.id)?.foldAll(false)}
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
    gap: 1px;
  }
</style>
