<!--
  Context-popup diagnostics: of each its severity with the page and the menu of its rule, what is wrong, why, and its first
  quick fixes; what of that shows, the user chooses for all problems. Pinned mode selects fixes with arrow keys and applies
  with Enter; the fix the pointer moved on or a key chose shows what it changes beside the popup, which closes with Escape.
-->
<script lang="ts">
  import { onDestroy, tick, untrack } from "svelte";
  import { commands, type Diagnostic } from "../api/bindings";
  import { call } from "../api/core";
  import { Requests } from "../async/requests";
  import { applyFirstFix, quickFixes } from "../actions/edit";
  import { actionKey } from "../actions/menus";
  import { learnMore, ruleMenu, shownMenu } from "../actions/problem";
  import { nextProblem } from "../actions/view";
  import { icons } from "../icons";
  import { type Beside, type Dwell, moved } from "../popup/side.svelte";
  import { uiSettings } from "../settings.svelte";
  import Popup from "../shell/Popup.svelte";
  import { plainEnter } from "../shell/keys";
  import type { Workspace } from "../shell/workspace.svelte";
  import { relatedLabel, relatedPlaces } from "./place";
  import { openLocation } from "./navigate";
  import { irisInProblems, labelsOf, withNames } from "../names.svelte";
  import Message from "./Message.svelte";
  import { NO_QUICK_FIXES, runFix, visibleFixCount } from "./quickfix";
  import { oneOf, t, worded } from "../i18n/i18n.svelte";

  let {
    ws,
    ids,
    revision,
    pinned = false,
    pinnings = 0,
    position = null,
    asked = false,
    keyed = false,
    beside,
    onclose,
  }: {
    ws: Workspace;
    ids: string[];
    revision: number;
    pinned?: boolean;
    /** Another number: it was pinned anew, maybe with the same problems. */
    pinnings?: number;
    /** „Problem 2 of 7“ while navigating with F2. */
    position?: { n: number; of: number } | null;
    /** The user asked for the fixes: they show whatever the settings say. */
    asked?: boolean;
    /** It was pinned with a key. */
    keyed?: boolean;
    /** What shows beside the popup. */
    beside?: Dwell<Beside>;
    onclose?: () => void;
  } = $props();

  /** The most diagnostics shown before „+n More“. */
  const MAX = 3;

  let diagnostics: Diagnostic[] = $state([]);
  let all = $state(false);
  /** The problems whose fixes all show. */
  let unfolded: ReadonlySet<string> = $state.raw(new Set());
  /** The chosen row, a fix or „More“, by its name: it stays chosen when the rows before it change. Once it is gone none
   *  is, so that Enter never applies the one that took its place. */
  let chosen: string | null = $state(null);
  let box: HTMLDivElement | undefined = $state();
  const uid = $props.id();

  /** The fixes show though the settings hide them. */
  let wanted = $state(false);
  $effect(() => {
    if (asked) wanted = true;
  });
  const showTitle = $derived(uiSettings.current?.problemTitle ?? true);
  const showExplanation = $derived(uiSettings.current?.problemExplanation ?? true);
  const showFixes = $derived(wanted || (uiSettings.current?.problemFixes ?? true));

  /** As asked for; where not all show at once, those with a fix come right after the first, at whose place the popup is:
   *  „More“ hides no fix behind problems without one. */
  const ordered = $derived.by(() => {
    if (diagnostics.length <= MAX) return diagnostics;
    const [at, ...rest] = diagnostics;
    return [at, ...rest.filter((d) => d.fixes.length > 0), ...rest.filter((d) => d.fixes.length === 0)];
  });
  const shown = $derived(all ? ordered : ordered.slice(0, MAX));
  /** What the fix `fi` of `d` is called whatever stands before it: the problem and its name, and which of that name. */
  const nameOf = (d: Diagnostic, fi: number): string => {
    const { name } = d.fixes[fi];
    return `${d.id} ${d.fixes.slice(0, fi).filter((fix) => fix.name === name).length} ${name}`;
  };
  /** A row the keys go through: the fix `fi`, or „More“ in the place of that fix and those after it. */
  interface Row {
    d: Diagnostic;
    fi: number;
    name: string;
    more: boolean;
  }
  const rowsOf = (d: Diagnostic): Row[] => {
    if (!showFixes) return [];
    const rows = d.fixes.map((_, fi): Row => ({ d, fi, name: nameOf(d, fi), more: false }));
    const count = visibleFixCount(rows.length);
    return unfolded.has(d.id) || rows.length === count ? rows : [...rows.slice(0, count), { d, fi: count, name: `${d.id} +`, more: true }];
  };
  const flat = $derived(shown.flatMap(rowsOf));
  const pick = $derived(flat.find((row) => row.name === chosen));
  /** The id of the element of `row`: the focus stays on the area, which names the chosen row. */
  const idOf = (row: Row) => `${uid}-${flat.findIndex(({ name }) => name === row.name)}`;
  // Fixes that show only now: the first is chosen, as when they show at once.
  $effect(() => {
    if (chosen === null && flat.length > 0) chosen = flat[0].name;
  });

  const loads = new Requests();
  onDestroy(() => loads.end());

  $effect(() => {
    const wantedIds = ids;
    void revision;
    const ticket = loads.next();
    // A list that follows its ids: a failure keeps what showed, and the next revision asks again.
    void withNames(call(commands.diagnosticsById(wantedIds)), irisInProblems)
      .then((found) => {
        if (!ticket.current) return;
        diagnostics = found;
        if (chosen === null || (!pinned && !pick)) chosen = flat[0]?.name ?? null;
      })
      .catch(() => {});
  });

  /** What the preview beside the popup shows for `row`: only a change without a question has one. */
  const changeOf = (row: Row): Beside | null => {
    const fix = row.d.fixes[row.fi];
    return !row.more && fix.kind.type === "Change" ? { type: "change", id: row.d.id, key: fix.key, fix: row.name } : null;
  };
  /** The preview of the row `row`, whose element is `element`, at once; none where it has none. */
  function preview(row: Row, element: HTMLElement | null | undefined) {
    const change = changeOf(row);
    if (change && element) beside?.focus(change, element);
    else beside?.leave();
  }
  /** The row chosen is the one Enter runs: the preview of another fix does not outlast the choice. */
  function pickRow(row: Row) {
    chosen = row.name;
    const target = beside?.target;
    if (target?.type === "change" && target.fix !== row.name) beside?.leave();
  }
  /** The row the pointer moved on since a key chose one. Rows that scroll under a resting pointer do not count, nor do
   *  its moves within one. */
  let pointed: string | null = null;
  function point(row: Row, element: HTMLElement) {
    if (pointed === row.name) return;
    pointed = row.name;
    pickRow(row);
    const change = changeOf(row);
    if (change) beside?.over(change, element);
  }
  function unpoint(element: HTMLElement) {
    pointed = null;
    beside?.leaving(element);
  }
  /** Chooses `row` with a key: it is in sight and shows its preview. */
  async function choose(row: Row) {
    pointed = null;
    pickRow(row);
    await tick();
    const element = box?.querySelector<HTMLElement>(".sel");
    element?.scrollIntoView?.({ block: "nearest" });
    preview(row, element);
  }
  // The fix whose preview shows is planned anew with the problems; once it is gone the preview is.
  $effect(() => {
    const rows = flat;
    untrack(() => {
      const target = beside?.target;
      if (target?.type !== "change") return;
      const now = rows.find((row) => row.name === target.fix);
      if (!now) beside?.leave();
      else if (now.d.fixes[now.fi].key !== target.key) preview(now, beside?.row);
    });
  });

  /** Where the focus was when the popup was pinned: the first focus goes to the area only from there or from inside
   *  the popup, never away from where the user went meanwhile. */
  let trigger: Element | null = null;
  /** The pinning whose first focus is still to come. */
  let focusDue = false;
  $effect(() => {
    void pinnings;
    if (!pinned) {
      focusDue = false;
      return;
    }
    trigger = untrack(() => document.activeElement);
    focusDue = true;
    // Focus moved elsewhere while the diagnostics come: the first focus is off, also if it comes back later.
    const moved = (event: FocusEvent) => {
      const to = event.target;
      if (to instanceof Element && to !== trigger && to.closest("[data-popup]") === null && !box?.contains(to)) focusDue = false;
    };
    document.addEventListener("focusin", moved);
    return () => document.removeEventListener("focusin", moved);
  });
  // The area stands once its diagnostics are there; then it takes the focus of the pinning.
  $effect(() => {
    void pinnings;
    if (!pinned || !box || !focusDue) return;
    focusDue = false;
    const active = document.activeElement;
    const popup = box.closest("[data-popup]") ?? box;
    if (active !== null && active !== document.body && active !== trigger && !popup.contains(active)) return;
    box.focus();
    // Asked for with a key: the first fix shows what it does, as one under the pointer.
    untrack(() => asked && keyed && pick && void choose(pick));
  });

  async function apply(d: Diagnostic, index: number) {
    onclose?.();
    await runFix(ws, d, index);
  }

  /** Runs `change`, after which the focused button may be gone: the keys go on in the area then. */
  async function unfold(change: () => void) {
    const inside = box?.contains(document.activeElement) ?? false;
    change();
    await tick();
    if (pinned && inside && !box?.contains(document.activeElement)) box?.focus();
  }
  /** Shows all fixes of a problem: the first that was not to be seen is chosen. */
  async function moreFixes(row: Row, keys: boolean) {
    await unfold(() => {
      unfolded = new Set([...unfolded, row.d.id]);
      chosen = nameOf(row.d, row.fi);
    });
    if (keys && pick) await choose(pick);
  }

  function onkeydown(event: KeyboardEvent) {
    // What the open menu took is its own.
    if (!pinned || event.defaultPrevented) return;
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const at = flat.findIndex((row) => row.name === chosen);
      const next = event.key === "ArrowDown" ? at + 1 : at < 0 ? flat.length - 1 : at - 1;
      if (flat.length > 0) void choose(flat[(next + flat.length) % flat.length]);
    } else if (event.key === "Enter" && event.altKey && event.shiftKey && !event.ctrlKey && !event.metaKey) {
      event.preventDefault();
      event.stopPropagation();
      if (event.repeat) return;
      const fix = flat[0];
      if (fix) void apply(fix.d, fix.fi);
      // None runs unseen.
      else wanted = true;
    } else if (event.key === "Enter" && event.altKey && !event.shiftKey && !event.ctrlKey && !event.metaKey) {
      // Show Quick Fixes, asked for in the popup that has them already: the chosen one shows what it does, and none runs.
      event.preventDefault();
      event.stopPropagation();
      wanted = true;
      box?.focus();
      const row = pick ?? flat[0];
      if (row) void choose(row);
    } else if (plainEnter(event) && event.target === box) {
      // Enter on a button inside (the page of the rule, a menu, More) is that button's.
      event.preventDefault();
      if (pick?.more) void moreFixes(pick, true);
      else if (pick) void apply(pick.d, pick.fi);
    }
  }
</script>

{#if diagnostics.length > 0}
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
  <div class="pa" class:pinned bind:this={box} tabindex={pinned ? 0 : -1} role="group" aria-label={t("menu-problems")} aria-activedescendant={pinned && pick ? idOf(pick) : undefined} {onkeydown}>
    {#each shown as d, i (d.id)}
      {@const context = { ws, d }}
      {@const labels = labelsOf(d.fixes.map((fix) => fix.title))}
      {@const rule = ruleMenu(ws, d, () => onclose?.())}
      <div class="pd" role="group" aria-label={worded(d.message)}>
        <div class="ph">
          <span class="ip-sev sev-{d.severity}">{t("problems-severity", { severity: oneOf(d.severity) })}</span>
          <div class="hb">
            {#if learnMore.shown?.(context)}
              <button type="button" role="link" class="ib sm help" title={t("tip-learn-more")} aria-label={t("learn-more-about", { topic: d.message })} onclick={() => learnMore.run?.(context)}>{@html icons.question}</button>
            {/if}
            <!-- Suppressions and rules live in the project settings; a single file has none. -->
            {#if rule.length > 0}
              <Popup entries={rule} label={t("action-configure-rule")}>
                {#snippet button({ trigger })}
                  <button type="button" class="ib sm pencil" title={t("action-configure-rule")} aria-label={t("action-configure-rule")} {...trigger}>{@html icons.pencil}</button>
                {/snippet}
              </Popup>
            {/if}
            {#if i === 0}
              <Popup entries={shownMenu(ws, () => (wanted = false))} label={t("problems-options")}>
                {#snippet button({ trigger })}
                  <button type="button" class="ib sm dots" title={t("problems-options")} aria-label={t("problems-options")} {...trigger}>{@html icons.dotsVertical}</button>
                {/snippet}
              </Popup>
            {/if}
          </div>
        </div>
        {#if showTitle}<div class="pt" data-tip={d.detail ? worded(d.detail) : undefined}><Message text={d.message} /></div>{/if}
        {#if showExplanation && d.detail}<div class="pdet"><Message text={d.detail} /></div>{/if}
        {#each relatedPlaces(d) as at}
          <button type="button" class="related" onclick={() => { onclose?.(); openLocation(ws, at, d); }}>
            {t("place-related", { place: relatedLabel(at) })}
          </button>
        {/each}
        {#if showFixes && d.fixes.length > 0}
          <ul class="fixes">
            {#each rowsOf(d) as row (row.name)}
              {@const selected = pinned && row.name === chosen}
              <li>
                {#if row.more}
                  <button
                    type="button"
                    id={idOf(row)}
                    class="mf"
                    class:sel={selected}
                    onclick={(event) => void moreFixes(row, event.detail === 0)}
                    onpointermove={(event) => moved(event) && point(row, event.currentTarget)}
                    onpointerleave={(event) => unpoint(event.currentTarget)}
                  >
                    {t("problems-more-fixes", { count: d.fixes.length - row.fi })}
                  </button>
                {:else}
                  <button
                    type="button"
                    id={idOf(row)}
                    class="fix"
                    class:sel={selected}
                    title={labels[row.fi].title}
                    onclick={() => void apply(d, row.fi)}
                    onpointermove={(event) => moved(event) && point(row, event.currentTarget)}
                    onpointerleave={(event) => unpoint(event.currentTarget)}
                    onfocus={(event) => {
                      pickRow(row);
                      preview(row, event.currentTarget);
                    }}
                  >
                    <span class="bulb">{@html icons.lightbulb}</span><span class="ft"><Message text={d.fixes[row.fi].title} plain cut={labels[row.fi].title !== undefined} /></span>
                    {#if flat[0]?.name === row.name}<span class="key">{actionKey(applyFirstFix)}</span>{/if}
                  </button>
                {/if}
              </li>
            {/each}
          </ul>
        {:else if showFixes && pinned}
          <!-- Asked for with Show Quick Fixes: it says there is none; a hover shows the problem alone. -->
          <div class="nofix">{worded(NO_QUICK_FIXES)}</div>
        {/if}
      </div>
    {/each}
    {#if !all && diagnostics.length > MAX}
      <button type="button" class="more" onclick={() => void unfold(() => (all = true))}>{t("popup-more", { count: diagnostics.length - MAX })}</button>
    {/if}
    <div class="pf">
      <span class="keys">{position
          ? t("problems-at", { at: position.n, count: position.of, key: actionKey(nextProblem) })
          : t("problems-keys", { fixes: actionKey(quickFixes), next: actionKey(nextProblem) })}</span>
    </div>
  </div>
{/if}

<style>
  .pa {
    position: relative;
    background: var(--bg-popup-problem);
    border-bottom: 1px solid var(--separator);
    outline: none;
  }
  .pd {
    padding: 8px 12px 6px;
  }
  .pd + .pd {
    border-top: 1px solid var(--separator);
  }
  .ph {
    display: flex;
    gap: 8px;
    align-items: center;
    min-height: 24px;
  }
  .hb {
    display: flex;
    gap: 2px;
    margin-left: auto;
    margin-right: -4px;
  }
  .pt {
    margin-top: 2px;
    font-weight: 600;
  }
  .ip-sev {
    flex: none;
    font-size: var(--size-badge);
    font-weight: 600;
    letter-spacing: 0.04em;
  }
  .sev-Error {
    color: var(--error);
  }
  .sev-Warning {
    color: var(--squiggle-warning);
  }
  .sev-WeakWarning {
    color: var(--squiggle-weak);
  }
  .sev-Info {
    color: var(--text-muted);
  }
  .pdet {
    margin-top: 3px;
    color: var(--text-muted);
    font-size: var(--size-list);
  }
  .related {
    color: var(--link);
    background: none;
    border: 0;
    min-height: 24px;
    display: block;
    margin-top: 3px;
    text-align: left;
    text-decoration: underline;
    overflow-wrap: anywhere;
  }
  .nofix {
    margin-top: 6px;
    color: var(--text-faint);
  }
  .fixes {
    margin: 6px 0 0;
    padding: 0;
    list-style: none;
  }
  .fix,
  .mf {
    display: flex;
    align-items: center;
    gap: 6px;
    width: 100%;
    min-height: 24px;
    padding: 2px 6px;
    border: 0;
    border-radius: var(--radius-control);
    background: none;
    color: var(--text);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .mf {
    padding-left: 26px;
    color: var(--link);
  }
  .fix:hover,
  .mf:hover {
    background: var(--hover-tint);
  }
  .fix.sel,
  .mf.sel {
    background: var(--bg-select);
  }
  .bulb {
    display: inline-flex;
    flex: none;
    color: var(--squiggle-warning);
  }
  .bulb :global(svg) {
    width: 14px;
    height: 14px;
  }
  .ft {
    flex: 1;
    min-width: 0;
  }
  .key {
    flex: none;
    font-size: var(--size-badge);
    color: var(--text-faint);
  }
  .more {
    margin: 0 12px 6px;
    padding: 0;
    border: 0;
    background: none;
    color: var(--link);
    font: inherit;
    font-size: var(--size-small);
    cursor: pointer;
  }
  .pf {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 4px 12px 6px;
    font-size: var(--size-small);
    color: var(--text-faint);
  }
</style>
