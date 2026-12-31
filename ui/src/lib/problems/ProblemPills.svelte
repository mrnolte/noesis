<!--
  One pill with the number of problems of each severity, and a hover/focus list of up to 50 of their messages. A click
  has the Problems window list exactly them.
  The skeleton covers the first load; the checking dot marks partial results.
-->
<script lang="ts">
  import { onDestroy, untrack } from "svelte";
  import { afterFocusEvent } from "../focus.svelte";
  import { commands, type Diagnostic, type Severity } from "../api/bindings";
  import { call } from "../api/core";
  import { Requests } from "../async/requests";
  import { actionTip } from "../actions/menus";
  import { nextProblem, previousProblem } from "../actions/view";
  import { icons } from "../icons";
  import { irisInProblems, withNames } from "../names.svelte";
  import Message from "./Message.svelte";
  import { SEVERITIES, SEVERITY_ICON } from "./severity";
  import { oneOf, t } from "../i18n/i18n.svelte";

  let {
    problems,
    onjump,
    onstep,
    onopen,
    leads = true,
  }: {
    problems: { counted: { id: string; severity: Severity }[]; pending: boolean; checking: boolean; revision: number };
    /** Jump to the problem with this diagnostic id. */
    onjump: (id: string) => void;
    onstep: (forward: boolean) => void;
    /** Have the Problems window list exactly these. */
    onopen: (ids: string[]) => void;
    /** Whether `onopen` leads to the Problems window: a window of editors has none. */
    leads?: boolean;
  } = $props();

  const CLASS: Record<Severity, string> = { Error: "e", Warning: "w", WeakWarning: "i", Info: "h" };
  const LIMIT = 50;
  /** There is a problem to step to. */
  const anywhere = $derived(problems.counted.some((p) => p.severity !== "Info"));

  /** The problems of each severity, once each: one with several places in the view is one problem, as in the Problems
   *  window. */
  const counts = $derived(
    SEVERITIES.map((severity) => ({ severity, ids: [...new Set(problems.counted.filter((p) => p.severity === severity).map((p) => p.id))] })).filter(
      (k) => k.ids.length > 0,
    ),
  );
  /** All of them, the most severe first. */
  const ids = $derived(counts.flatMap((k) => k.ids));
  const told = $derived(counts.map((k) => t("problems-count", { severity: oneOf(k.severity), count: k.ids.length })).join(", "));

  /** Whether the list shows. */
  let open = $state(false);
  type Wanted = { revision: number; ids: string[] };
  /** The diagnostics of the open list, with what they were asked for. */
  let listed = $state.raw<{ wanted: Wanted; items: Diagnostic[] } | null>(null);
  const lists = new Requests();
  onDestroy(() => lists.end());

  /** What the open list holds: the problems in the revision shown. Another revision asks again, and the list of the
   *  one before no longer shows. */
  const wanted = $derived<Wanted | null>(open && ids.length > 0 ? { revision: problems.revision, ids: ids.slice(0, LIMIT) } : null);
  const shown = $derived(listed !== null && wanted !== null && same(listed.wanted, wanted) ? listed.items : []);

  function same(a: Wanted, b: Wanted): boolean {
    return a.revision === b.revision && a.ids.length === b.ids.length && a.ids.every((id, i) => id === b.ids[i]);
  }

  $effect(() => {
    const asked = wanted;
    if (asked === null) {
      lists.drop();
      return;
    }
    const have = untrack(() => listed);
    if (have !== null && same(have.wanted, asked)) return;
    const ticket = lists.next();
    // A list that follows its ids, not an action: a failure is no message, the next opening asks again.
    withNames(call(commands.diagnosticsById(asked.ids)), irisInProblems).then(
      (items) => {
        if (ticket.current) listed = { wanted: asked, items };
      },
      () => {
        // Nothing kept: the next opening asks again.
        if (ticket.current) listed = null;
      },
    );
  });
</script>

{#if problems.pending || counts.length > 0 || problems.checking}
<span class="pp" role="group" aria-label={t("menu-problems")}>
  {#if problems.pending}
    <span class="skel" role="img" aria-busy="true" aria-label={t("problems-checking")}></span>
  {:else}
    {#if counts.length > 0}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <span class="wrap" onpointerenter={() => (open = true)} onpointerleave={() => (open = false)} onfocusin={afterFocusEvent(() => (open = true))} onfocusout={afterFocusEvent(() => (open = false))}>
        <button type="button" class="pill" title={leads ? t("problems-open", { counts: told }) : told} aria-label={told} onclick={() => onopen(ids)}>
          {#each counts as k (k.severity)}
            <span class="n {CLASS[k.severity]}"><span class="ic">{@html SEVERITY_ICON[k.severity]}</span>{k.ids.length}</span>
          {/each}
        </button>
        {#if open && shown.length > 0}
          <!-- For the pointer: Tab passes the list and its entries, as the list goes with the focus. The arrows beside
               it lead a keyboard to each problem. -->
          <div class="pop" tabindex="-1">
            {#each shown as d (d.id)}
              <button type="button" class="item" tabindex="-1" onclick={() => onjump(d.id)}>
                <span class="msg"><Message text={d.message} /></span>
                <span class="where">{d.locations[0]?.line ?? ""}</span>
              </button>
            {/each}
            {#if ids.length > LIMIT}
              <button type="button" class="more" tabindex="-1" onclick={() => onopen(ids)}>{t("popup-more", { count: ids.length - LIMIT })}</button>
            {/if}
          </div>
        {/if}
      </span>
    {/if}
  {/if}
  {#if problems.checking}<span class="busy" role="status" aria-label={t("problems-still-checking")} title={t("problems-still-checking-project")}></span>{/if}
  {#if counts.length > 0 || !problems.pending}
    <button type="button" class="ib sm" disabled={!anywhere} title={actionTip(previousProblem)} aria-label={t("action-previous-problem")} onclick={() => onstep(false)}>{@html icons.caretUp}</button>
    <button type="button" class="ib sm" disabled={!anywhere} title={actionTip(nextProblem)} aria-label={t("action-next-problem")} onclick={() => onstep(true)}>{@html icons.caretDown}</button>
  {/if}
</span>
{/if}

<style>
  .pp {
    display: inline-flex;
    align-items: center;
    /* The arrows are 22 px wide: with this each has the 24 px a target needs. */
    gap: 2px;
  }
  .wrap {
    position: relative;
    display: inline-flex;
  }
  /* A filled capsule without an edge, beside the editor's tools. */
  .pill {
    gap: 7px;
    height: auto;
    padding: 1px 7px 1px 5px;
    border-radius: var(--radius-island);
    background: var(--bg-hover);
    box-shadow: none;
    color: var(--text);
    font-size: var(--size-small);
    cursor: default;
  }
  button.pill {
    cursor: pointer;
  }
  .n {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
  .ic {
    display: inline-flex;
  }
  .ic :global(svg) {
    width: 13px;
    height: 13px;
  }
  .e .ic {
    color: var(--error);
  }
  .w .ic {
    color: var(--squiggle-warning);
  }
  .i .ic {
    color: var(--squiggle-weak);
  }
  .h .ic {
    color: var(--text-muted);
  }
  .busy {
    width: 6px;
    height: 6px;
    margin: 0 4px;
    border-radius: 50%;
    background: var(--accent);
    animation: pulse 1s ease-in-out infinite;
  }
  @keyframes pulse {
    50% {
      opacity: 0.25;
    }
  }
  .skel {
    width: 54px;
    height: 16px;
    border-radius: var(--radius-popup);
    background: var(--bg-hover);
  }
  .pop {
    position: absolute;
    top: 100%;
    right: 0;
    z-index: 9;
    display: flex;
    flex-direction: column;
    width: 420px;
    max-height: 320px;
    overflow: auto;
    overscroll-behavior: none;
    padding: 4px;
    margin-top: 2px;
    border: 1px solid var(--border-popup);
    border-radius: var(--radius-popup);
    background: var(--bg-popup);
    box-shadow: var(--shadow-menu);
  }
  .item,
  .more {
    display: flex;
    gap: 8px;
    justify-content: space-between;
    padding: 3px 8px;
    border: 0;
    border-radius: var(--radius-control);
    background: none;
    color: var(--text);
    font: inherit;
    font-size: var(--size-list);
    text-align: left;
    cursor: pointer;
  }
  .item:hover,
  .more:hover {
    background: var(--hover-tint);
  }
  .msg {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .where {
    flex: none;
    color: var(--text-faint);
  }
  .more {
    color: var(--link);
  }
</style>
