<!--
  Counted problems by severity, with up to 50 diagnostic messages per hover/focus list.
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
  import Message from "./Message.svelte";
  import { oneOf, t } from "../i18n/i18n.svelte";

  let {
    problems,
    onjump,
    onstep,
    onmore,
  }: {
    problems: { counted: { id: string; severity: Severity }[]; pending: boolean; checking: boolean; revision: number };
    /** Jump to the problem with this diagnostic id. */
    onjump: (id: string) => void;
    onstep: (forward: boolean) => void;
    /** Open the Problems window. */
    onmore: () => void;
  } = $props();

  const KINDS: { severity: Severity; icon: string; cls: string }[] = [
    { severity: "Error", icon: icons.xCircle, cls: "e" },
    { severity: "Warning", icon: icons.warning, cls: "w" },
    { severity: "WeakWarning", icon: icons.info, cls: "i" },
  ];
  const LIMIT = 50;
  /** There is a problem to go to. */
  const anywhere = $derived(problems.counted.length > 0);

  /** The problems of each severity, once each: one with several places in the view is one problem, as in the Problems
   *  window. */
  const counts = $derived(
    KINDS.map((k) => ({ ...k, ids: [...new Set(problems.counted.filter((p) => p.severity === k.severity).map((p) => p.id))] })).filter((k) => k.ids.length > 0),
  );

  /** The pill whose list shows. */
  let open: Severity | null = $state(null);
  type Wanted = { revision: number; ids: string[] };
  /** The diagnostics of the open pill, with what they were asked for. */
  let listed = $state.raw<{ wanted: Wanted; items: Diagnostic[] } | null>(null);
  const lists = new Requests();
  onDestroy(() => lists.end());

  /** What the open pill lists: its problems in the revision shown. Another pill or revision asks again, and the list
   *  of the one before no longer shows. */
  const wanted = $derived.by((): Wanted | null => {
    const ids = open === null ? undefined : counts.find((k) => k.severity === open)?.ids;
    return ids === undefined ? null : { revision: problems.revision, ids: ids.slice(0, LIMIT) };
  });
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
    call(commands.diagnosticsById(asked.ids)).then(
      (items) => {
        if (ticket.current) listed = { wanted: asked, items };
      },
      () => {
        // Nothing kept: the next opening asks again.
        if (ticket.current) listed = null;
      },
    );
  });

  function show(severity: Severity) {
    open = severity;
  }
</script>

{#if problems.pending || counts.length > 0 || problems.checking}
<span class="pp" role="group" aria-label={t("menu-problems")}>
  {#if problems.pending}
    <span class="skel" role="img" aria-busy="true" aria-label={t("problems-checking")}></span>
  {:else}
    {#each counts as k (k.severity)}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <span class="wrap" onpointerenter={() => show(k.severity)} onpointerleave={() => (open = null)} onfocusin={afterFocusEvent(() => show(k.severity))} onfocusout={afterFocusEvent(() => (open = null))}>
        <button type="button" class="pill {k.cls}" title={t("problems-count", { severity: oneOf(k.severity), count: k.ids.length })} aria-label={t("problems-count", { severity: oneOf(k.severity), count: k.ids.length })} onclick={() => onjump(k.ids[0])}>
          <span class="ic">{@html k.icon}</span>{k.ids.length}
        </button>
        {#if open === k.severity && shown.length > 0}
          <!-- For the pointer: Tab passes the list and its entries, as the list goes with the focus. The arrows beside
               it lead a keyboard to each problem. -->
          <div class="pop" tabindex="-1">
            {#each shown as d (d.id)}
              <button type="button" class="item" tabindex="-1" onclick={() => onjump(d.id)}>
                <span class="msg"><Message text={d.message} /></span>
                <span class="where">{d.locations[0]?.line ?? ""}</span>
              </button>
            {/each}
            {#if k.ids.length > LIMIT}
              <button type="button" class="more" tabindex="-1" onclick={onmore}>{t("popup-more", { count: k.ids.length - LIMIT })}</button>
            {/if}
          </div>
        {/if}
      </span>
    {/each}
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
    gap: 0;
  }
  .wrap {
    position: relative;
    display: inline-flex;
  }
  /* A filled capsule without an edge, beside the editor's tools. */
  .pill {
    gap: 4px;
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
  .ok {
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
