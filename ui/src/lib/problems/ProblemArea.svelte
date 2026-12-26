<!--
  Context-popup diagnostics, fixes, suppression and the page of each rule. Pinned mode selects fixes with arrow keys,
  applies with Enter and closes with Escape; the selected Change fix has a delayed inline preview.
-->
<script lang="ts">
  import { onDestroy, untrack } from "svelte";
  import { commands, type Diagnostic, type QuickFixPreview } from "../api/bindings";
  import { call } from "../api/core";
  import { Requests } from "../async/requests";
  import { hasProjectSettings } from "../actions/context";
  import { applyFirstFix, quickFixes } from "../actions/edit";
  import { actionKey } from "../actions/menus";
  import { nextProblem } from "../actions/view";
  import { rulePage } from "../docs";
  import { icons } from "../icons";
  import LearnMore from "../LearnMore.svelte";
  import Tokens from "../row/Tokens.svelte";
  import type { Workspace } from "../shell/workspace.svelte";
  import { relatedLabel, relatedPlaces } from "./place";
  import { openLocation } from "./navigate";
  import Message from "./Message.svelte";
  import { NO_QUICK_FIXES, switchRuleOff, runFix, suppress } from "./quickfix";
  import { oneOf, t, worded } from "../i18n/i18n.svelte";

  let {
    ws,
    ids,
    revision,
    pinned = false,
    position = null,
    onclose,
  }: {
    ws: Workspace;
    ids: string[];
    revision: number;
    pinned?: boolean;
    /** „Problem 2 of 7“ while navigating with F2. */
    position?: { n: number; of: number } | null;
    onclose?: () => void;
  } = $props();

  /** The most diagnostics shown before „+n More“. */
  const MAX = 3;

  let diagnostics: Diagnostic[] = $state([]);
  let all = $state(false);
  let menu = $state(false);
  /** The chosen fix by its name: it stays chosen when the fixes before it change. Once it is gone none is, so that Enter
   *  never applies the one that took its place. */
  let chosen: string | null = $state(null);
  let side: QuickFixPreview | null = $state(null);
  let box: HTMLDivElement | undefined = $state();

  const shown = $derived(all ? diagnostics : diagnostics.slice(0, MAX));
  /** What the fix `fi` of `d` is called whatever stands before it: the problem and its title, and which of that title. */
  const nameOf = (d: Diagnostic, fi: number): string => {
    const title = JSON.stringify(d.fixes[fi].title);
    return `${d.id} ${d.fixes.slice(0, fi).filter((fix) => JSON.stringify(fix.title) === title).length} ${title}`;
  };
  const flat = $derived(shown.flatMap((d) => d.fixes.map((_, fi) => ({ d, fi, name: nameOf(d, fi) }))));
  const pick = $derived(flat.find((f) => f.name === chosen));

  const loads = new Requests();
  const previews = new Requests();
  onDestroy(() => {
    loads.end();
    previews.end();
  });

  $effect(() => {
    const wanted = ids;
    void revision;
    const ticket = loads.next();
    // A list that follows its ids: a failure keeps what showed, and the next revision asks again.
    void call(commands.diagnosticsById(wanted))
      .then((found) => {
        if (!ticket.current) return;
        diagnostics = found;
        if (chosen === null || (!pinned && !pick)) chosen = flat[0]?.name ?? null;
      })
      .catch(() => {});
  });

  // The preview of the chosen fix, once the choice rests for a moment.
  $effect(() => {
    side = null;
    if (!pinned || !pick || pick.d.fixes[pick.fi].kind.type !== "Change") return;
    const ticket = previews.next();
    const timer = setTimeout(() => {
      void call(commands.previewQuickFix(pick.d.id, pick.d.fixes[pick.fi].key, null))
        .then((p) => {
          if (ticket.current) side = p;
        })
        .catch(() => {});
    }, 150);
    return () => {
      clearTimeout(timer);
      previews.drop();
    };
  });

  /** Where the focus was when the popup was pinned: the first focus goes to the area only from there or from inside
   *  the popup, never away from where the user went meanwhile. */
  let trigger: Element | null = null;
  /** The pinning whose first focus is still to come. */
  let focusDue = false;
  $effect(() => {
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
    if (!pinned || !box || !focusDue) return;
    focusDue = false;
    const active = document.activeElement;
    const popup = box.closest("[data-popup]") ?? box;
    if (active === null || active === document.body || active === trigger || popup.contains(active)) box.focus();
  });

  async function apply(d: Diagnostic, index: number) {
    onclose?.();
    await runFix(ws, d, index);
  }

  function onkeydown(event: KeyboardEvent) {
    if (!pinned) return;
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      onclose?.();
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const at = flat.findIndex((f) => f.name === chosen);
      const next = event.key === "ArrowDown" ? at + 1 : at < 0 ? flat.length - 1 : at - 1;
      if (flat.length > 0) chosen = flat[(next + flat.length) % flat.length].name;
    } else if (event.key === "Enter" && event.altKey && event.shiftKey && !event.ctrlKey && !event.metaKey) {
      event.preventDefault();
      event.stopPropagation();
      const fix = flat[0];
      if (fix && !event.repeat) void apply(fix.d, fix.fi);
    } else if (event.key === "Enter" && event.target === box) {
      // Enter on a button inside (Suppress, Close, More, a menu) is that button's.
      event.preventDefault();
      if (pick) void apply(pick.d, pick.fi);
    }
  }

  const first = $derived(diagnostics[0]);
</script>

{#if diagnostics.length > 0}
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
  <div class="pa" class:pinned bind:this={box} tabindex={pinned ? 0 : -1} role="group" aria-label={t("menu-problems")} {onkeydown}>
    {#if pinned}
      <button type="button" class="x" title={t("button-close-esc")} aria-label={t("button-close")} onclick={() => onclose?.()}>{@html icons.x}</button>
    {/if}
    {#each shown as d (d.id)}
      <div class="pd">
        <div class="ph">
          <span class="ip-sev sev-{d.severity}">{t("problems-severity", { severity: oneOf(d.severity) })}</span>
          <Message text={d.message} />
        </div>
        {#if d.detail}<div class="pdet"><Message text={d.detail} /></div>{/if}
        {#each relatedPlaces(d) as at}
          <button type="button" class="related" onclick={() => { onclose?.(); openLocation(ws, at, d); }}>
            {t("place-related", { place: relatedLabel(at) })}
          </button>
        {/each}
        {#if d.fixes.length > 0}
          <ul class="fixes">
            {#each d.fixes as fix, fi (nameOf(d, fi))}
              {@const name = nameOf(d, fi)}
              <li>
                <button type="button" class="fix" class:sel={pinned && name === chosen} onclick={() => void apply(d, fi)} onpointerenter={() => (chosen = name)}>
                  <span class="bulb">{@html icons.lightbulb}</span><span class="ft"><Message text={fix.title} /></span>
                  {#if flat[0]?.d.id === d.id && fi === 0}<span class="key">{actionKey(applyFirstFix)}</span>{/if}
                </button>
                {#if pinned && name === chosen && side && (side.added.length > 0 || side.removed.length > 0 || side.warnings.length > 0)}
                  <div class="pv">
                    {#each side.removed as tokens, i (i)}<div class="l rm"><span>−</span><Tokens {tokens} /></div>{/each}
                    {#each side.added as tokens, i (i)}<div class="l ad"><span>+</span><Tokens {tokens} /></div>{/each}
                    {#each side.warnings as warning, i (i)}<div class="warned"><Message text={warning} /></div>{/each}
                  </div>
                {/if}
              </li>
            {/each}
          </ul>
        {:else if pinned}
          <!-- Asked for with Show Quick Fixes: it says there is none; a hover shows the problem alone. -->
          <div class="nofix">{worded(NO_QUICK_FIXES)}</div>
        {/if}
        <LearnMore href={rulePage(d.rule)} topic={d.message} onfail={(err) => ws.report(err)} />
      </div>
    {/each}
    {#if !all && diagnostics.length > MAX}
      <button type="button" class="more" onclick={() => (all = true)}>{t("popup-more", { count: diagnostics.length - MAX })}</button>
    {/if}
    <div class="pf">
      <!-- Suppressions and rules live in the project settings; a single file has none. -->
      {#if hasProjectSettings(ws)}
        <span class="sup">
          <button type="button" class="sbtn" aria-expanded={menu} onclick={() => (menu = !menu)}>{t("problems-suppress")}</button>
          {#if menu && first}
            <div class="smenu" role="menu">
              {#if first.suppressible}
                <button type="button" role="menuitem" onclick={() => { menu = false; onclose?.(); void suppress(ws, first, "Here"); }}>{t("action-suppress-here")}</button>
              {/if}
              <button type="button" role="menuitem" onclick={() => { menu = false; onclose?.(); void suppress(ws, first, "File"); }}>{t("action-suppress-in-file")}</button>
              <button type="button" role="menuitem" onclick={() => { menu = false; onclose?.(); void switchRuleOff(ws, first); }}>{t("action-disable-this-rule", { rule: first.rule })}</button>
              <button type="button" role="menuitem" onclick={() => { menu = false; onclose?.(); ws.editRule(first.rule); }}>{t("action-edit-rule")}</button>
            </div>
          {/if}
        </span>
      {/if}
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
    align-items: baseline;
    padding-right: 18px;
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
  .fix {
    display: flex;
    align-items: center;
    gap: 6px;
    width: 100%;
    padding: 2px 6px;
    border: 0;
    border-radius: var(--radius-control);
    background: none;
    color: var(--text);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .fix:hover {
    background: var(--hover-tint);
  }
  .fix.sel {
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
  .pv {
    margin: 2px 0 4px 26px;
    padding: 4px 6px;
    border-radius: var(--radius-control);
    background: var(--bg-popup);
    font-family: var(--font-mono);
    font-size: var(--size-small);
  }
  .l {
    display: flex;
    gap: 6px;
  }
  .rm {
    color: var(--diff-removed);
  }
  .ad {
    color: var(--diff-added);
    font-weight: 600;
  }
  .warned {
    color: var(--warning-text);
    font-family: var(--font-ui);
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
  .sup {
    position: relative;
  }
  .sbtn {
    padding: 0 4px;
    border: 0;
    border-radius: var(--radius-control);
    background: none;
    color: var(--link);
    font: inherit;
    cursor: pointer;
  }
  .smenu {
    position: absolute;
    left: 0;
    bottom: 100%;
    z-index: 1;
    display: flex;
    flex-direction: column;
    min-width: 180px;
    padding: 4px;
    border: 1px solid var(--border-popup);
    border-radius: var(--radius-popup);
    background: var(--bg-popup);
    box-shadow: var(--shadow-menu);
  }
  .smenu button {
    padding: 3px 8px;
    border: 0;
    border-radius: var(--radius-control);
    background: none;
    color: var(--text);
    font: inherit;
    text-align: left;
    white-space: nowrap;
    cursor: pointer;
  }
  .smenu button:hover {
    background: var(--hover-tint);
  }
  .x {
    position: absolute;
    top: 6px;
    right: 8px;
    display: inline-flex;
    padding: 2px;
    border: 0;
    border-radius: var(--radius-control);
    background: none;
    color: var(--text-faint);
    cursor: pointer;
  }
  .x:hover {
    color: var(--text);
    background: var(--hover-tint);
  }
  .x :global(svg) {
    width: 12px;
    height: 12px;
  }
</style>
