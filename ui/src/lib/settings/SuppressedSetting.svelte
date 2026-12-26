<!--
  The suppressions of the project by rule, each with its file and place. One marked to go stays, struck through, until
  Apply removes it. The list is one stop of Tab: the arrow keys move in it, Delete marks and keeps.
-->
<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import { t, worded } from "../i18n/i18n.svelte";
  import Message from "../problems/Message.svelte";
  import { arrowFocus } from "../shell/keynav";
  import type { Workspace } from "../shell/workspace.svelte";
  import Hit from "../tools/Hit.svelte";
  import type { SettingsDraft } from "./draft.svelte";
  import Note from "../shell/Note.svelte";
  import Prose from "./Prose.svelte";
  import type { Suppression } from "./suppressed.svelte";

  let { draft, ws }: { draft: SettingsDraft; ws: Workspace } = $props();

  const list = $derived(draft.suppressed);
  const without = $derived(draft.state !== null && draft.state.project === null ? draft.locked("Project") : null);
  let box: HTMLElement | undefined = $state();
  let heading: HTMLElement | undefined = $state();
  /** The entry with the stop of Tab. */
  let current = $state<string | null>(null);

  onMount(() => {
    // Files that come and go: an entry says when the file it is for is gone.
    const stops = [ws.onDiagnostics(() => void list.load()), ws.onFiles(() => void list.load())];
    return () => stops.forEach((stop) => stop());
  });
  // Another project, a missed event, or a settings file changed.
  $effect(() => {
    void ws.resyncs;
    if (draft.state !== null && draft.state.project !== null) untrack(() => void list.load());
  });

  /** The suppressions by rule, in the order the rules come in the file. */
  const byRule = $derived.by(() => {
    const groups = new Map<string, Suppression[]>();
    for (const row of list.rows ?? []) groups.set(row.of.rule, [...(groups.get(row.of.rule) ?? []), row]);
    return [...groups];
  });
  const stop = $derived.by(() => {
    const ids = byRule.flatMap(([, rows]) => rows.map(({ id }) => id));
    return current !== null && ids.includes(current) ? current : ids[0];
  });
  const buttons = () => [...(box?.querySelectorAll<HTMLElement>("[data-suppressed]") ?? [])];

  // An entry that goes while it has the focus leaves it to the one after it, the last one to the heading.
  $effect.pre(() => {
    void list.rows;
    const before = buttons();
    const at = before.indexOf(document.activeElement as HTMLElement);
    if (at < 0) return;
    void tick().then(() => {
      if (before[at].isConnected) return;
      const next = before.slice(at).find((button) => button.isConnected) ?? buttons().at(-1) ?? heading;
      next?.focus();
    });
  });

  const what = ({ of }: Suppression) => ({ rule: draft.ruleTitle(of.rule), file: of.file, place: of.place });

  function onkeydown(event: KeyboardEvent, id: string) {
    if (event.key === "Delete") {
      event.preventDefault();
      list.toggle(id);
    } else arrowFocus(buttons(), event);
  }
</script>

<section class="suppressed" aria-labelledby="suppressed-title">
  <div class="head">
    <h3 id="suppressed-title" tabindex="-1" bind:this={heading}><Hit text={t("settings-suppressed")} query={draft.query} /></h3>
    {#if list.orphaned}<button type="button" class="btn" onclick={() => { list.markOrphaned(); buttons()[0]?.focus(); }}>{t("settings-remove-orphaned")}</button>{/if}
  </div>
  {#if without}
    <Note><Prose text={worded(draft.named(without))} /></Note>
  {:else if list.error}
    <Note kind="error">
      <Prose text={worded(list.error)} />
      <button type="button" class="act" onclick={() => void list.load()}>{t("settings-try-again")}</button>
    </Note>
  {:else if list.rows?.length === 0}
    <p class="none">{t("settings-none-suppressed")}</p>
  {/if}
  {#if !without && byRule.length > 0}
    <div bind:this={box}>
      {#each byRule as [rule, rows] (rule)}
        <div class="rule">{worded(draft.ruleTitle(rule))}</div>
        <ul aria-label={worded(draft.ruleTitle(rule))}>
          {#each rows as row (row.id)}
            {@const marked = list.isMarked(row.id)}
            <li class:marked>
              <div class="entry">
                <span class="what"><span class="file">{row.of.file}</span><span class="place"><Message text={row.of.place} /></span></span>
                {#if row.of.stale}<Note kind="warn">{t("settings-orphaned", { why: row.of.stale })}</Note>{/if}
              </div>
              <button
                type="button"
                class="act"
                data-suppressed
                data-marked={marked ? "" : undefined}
                tabindex={row.id === stop ? 0 : -1}
                aria-label={t(marked ? "settings-keep-named" : "settings-unsuppress-named", what(row))}
                onfocus={() => (current = row.id)}
                onkeydown={(e) => onkeydown(e, row.id)}
                onclick={() => list.toggle(row.id)}>{t(marked ? "settings-keep" : "settings-unsuppress")}</button
              >
            </li>
          {/each}
        </ul>
      {/each}
    </div>
  {/if}
</section>

<style>
  .suppressed {
    margin-top: 18px;
  }
  .head {
    display: flex;
    align-items: center;
    gap: 10px;
    padding-bottom: 4px;
    border-bottom: 1px solid var(--border);
  }
  h3 {
    flex: 1;
    margin: 0;
    font-size: var(--size-ui);
    font-weight: 600;
    color: var(--text-strong);
  }
  .rule {
    margin-top: 10px;
    font-weight: 600;
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: flex;
    align-items: baseline;
    gap: 12px;
    padding: 4px 0 4px 22px;
    font-size: var(--size-list);
  }
  .entry {
    flex: 1;
    min-width: 0;
  }
  .what {
    display: flex;
    flex-wrap: wrap;
    gap: 0 12px;
    overflow-wrap: anywhere;
  }
  .what span {
    min-width: 0;
  }
  .file {
    color: var(--text-muted);
  }
  .marked .what {
    text-decoration: line-through;
    color: var(--text-faint);
  }
  .act {
    flex: none;
    padding: 0;
    border: 0;
    background: none;
    color: var(--link);
    font: inherit;
    cursor: pointer;
  }
  .act:hover {
    text-decoration: underline;
  }
  .none {
    color: var(--text-faint);
  }
</style>
