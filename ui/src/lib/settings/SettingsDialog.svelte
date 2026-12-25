<!--
  The settings: pages on the left with a search over all of them, the options of the page on the right. What is changed
  waits for Apply or OK; while the dialog is open it follows changes made elsewhere.
-->
<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import { commands } from "../api/bindings";
  import { call, Refused } from "../api/core";
  import { t, worded } from "../i18n/i18n.svelte";
  import { icons } from "../icons";
  import { overlayScroll } from "../scroll/overlay";
  import Dialog, { type ClosedBy } from "../shell/Dialog.svelte";
  import { composing } from "../shell/keys";
  import type { Workspace } from "../shell/workspace.svelte";
  import Hit from "../tools/Hit.svelte";
  import { SettingsDraft } from "./draft.svelte";
  import Prose from "./Prose.svelte";
  import RulesSetting from "./RulesSetting.svelte";
  import SettingRow from "./SettingRow.svelte";
  import SuppressedSetting from "./SuppressedSetting.svelte";

  let { ws, onclose }: { ws: Workspace; onclose: () => void } = $props();

  const draft = new SettingsDraft();
  // svelte-ignore state_referenced_locally
  draft.chosen = ws.settingsPage;
  /** The rule to go to, until it shows. */
  // svelte-ignore state_referenced_locally
  let rule = ws.settingsRule;
  // svelte-ignore state_referenced_locally
  ws.settingsRule = null;
  function takeRule(): string | null {
    const taken = rule;
    rule = null;
    return taken;
  }
  let search: HTMLInputElement | undefined = $state();
  let nav: HTMLElement | undefined = $state();
  let content: HTMLElement | undefined = $state();
  let ok: HTMLButtonElement | undefined = $state();
  /** Whether the dialog still shows, for answers that come late. */
  let open = true;

  onMount(() => {
    if (rule === null) search?.focus();
    const stops = [ws.onSettings(() => void draft.load()), ws.onFiles(() => void draft.load())];
    return () => {
      open = false;
      for (const stop of stops) stop();
      draft.end();
    };
  });

  // Another project, a missed event, or another set of ontologies: what the files say, and what they say in vain, is
  // read again.
  const loaded = $derived((ws.project?.documents ?? []).map((doc) => doc.key).join("\n"));
  $effect(() => {
    void ws.resyncs;
    void ws.project?.root;
    void loaded;
    untrack(() => void draft.load());
  });

  /** The files of the project's own ontologies, as the settings name them. */
  const documents = $derived((ws.project?.documents ?? []).flatMap((doc) => (doc.origin.type === "Project" ? [doc.key] : [])).sort());
  /** Their names without the folder, each once. */
  const files = $derived([...new Set(documents.map((key) => key.slice(key.lastIndexOf("/") + 1)))].sort());

  const blocked = $derived(draft.blocked());

  function choose(page: string) {
    draft.chosen = page;
    ws.settingsPage = page;
    if (content) content.scrollTop = 0;
  }

  async function save(close: boolean) {
    // While it saves, what had the focus is inert; Escape needs it within the dialog.
    const before = document.activeElement;
    const frame = content?.closest<HTMLElement>("[role=dialog]");
    frame?.focus();
    const saved = await draft.apply();
    if (!open) {
      if (!saved && draft.error) ws.report(new Refused(draft.error));
    } else if (saved && close) onclose();
    else {
      await tick();
      if (document.activeElement !== frame && document.activeElement !== document.body) return;
      // „Apply“ may have nothing left to do.
      const back = before instanceof HTMLElement && before.isConnected && !before.matches(":disabled") ? before : ok;
      back?.focus();
    }
  }

  function closeBy(by: ClosedBy) {
    if (by === "escape" && draft.query !== "") draft.query = "";
    // A click beside it would lose what was changed.
    else if (by !== "backdrop" || !draft.changed) onclose();
  }

  function openFile() {
    onclose();
    void call(commands.userSettingsFile())
      .then((path) => ws.openFile(path))
      .catch((err) => ws.report(err));
  }

  async function onsearchkey(event: KeyboardEvent) {
    if (event.key !== "Enter" || composing(event)) return;
    event.preventDefault();
    await tick();
    content?.querySelector<HTMLElement>(":is(input, select, button):not(:disabled)")?.focus();
  }

  /** The list of pages is one stop of Tab; its keys choose the page. */
  function onnavkey(event: KeyboardEvent) {
    const pages = draft.hits.map(({ page }) => page.id);
    const at = pages.indexOf(draft.shown?.page.id ?? "");
    const next = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: pages.length - 1 }[event.key];
    if (next === undefined) return;
    event.preventDefault();
    const page = pages[Math.min(Math.max(next, 0), pages.length - 1)];
    if (page === undefined) return;
    choose(page);
    nav?.querySelector<HTMLElement>(`[data-page="${page}"]`)?.focus();
  }
</script>

<Dialog
  wide
  title={t("settings-title")}
  onsubmit={() => void save(true)}
  submitReady={blocked === null && draft.state !== null}
  busy={draft.saving}
  onclose={closeBy}
>
  <div class="settings" inert={draft.saving}>
    <div class="side">
      <label class="search">
        <span class="si" aria-hidden="true">{@html icons.magnifyingGlass}</span>
        <input class="in" bind:this={search} bind:value={draft.query} placeholder={t("settings-search")} aria-label={t("settings-search")} spellcheck="false" autocomplete="off" onkeydown={onsearchkey} />
      </label>
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
      <nav aria-label={t("settings-pages")} bind:this={nav} onkeydown={onnavkey} use:overlayScroll>
        {#each draft.hits as { page }, at (page.id)}
          {@const group = page.group ? worded(page.group) : null}
          {@const before = at > 0 ? draft.hits[at - 1].page.group : null}
          {#if group !== null && group !== (before ? worded(before) : null)}<div class="group">{group}</div>{/if}
          <button
            type="button"
            class="page"
            class:in-group={group !== null}
            class:on={page.id === draft.shown?.page.id}
            data-page={page.id}
            aria-current={page.id === draft.shown?.page.id ? "page" : undefined}
            tabindex={page.id === draft.shown?.page.id ? 0 : -1}
            onclick={() => choose(page.id)}
          >
            <Hit text={worded(page.title)} query={draft.query} />
            {#if draft.blocked(page)}{@const why = worded(draft.blocked(page)!)}<span class="bad" role="img" aria-label={why} title={why}>{@html icons.warningCircle}</span>{/if}
          </button>
        {/each}
      </nav>
    </div>
    <section class="content" aria-label={draft.shown ? worded(draft.shown.page.title) : t("settings-title")} bind:this={content} use:overlayScroll>
      <div class="sr" role="status">{draft.query.trim() === "" ? "" : t("settings-hits", { count: draft.count })}</div>
      {#if draft.shown}
        {@const { page, rows, suppressed } = draft.shown}
        <h2>{#if page.group}<span class="crumb">{worded(page.group)}</span><span class="crumb" aria-hidden="true">›</span>{/if}<span>{worded(page.title)}</span></h2>
        {#each rows as { spec, heading, waits, groups } (spec.key)}
          {#if heading}<h3><Hit text={worded(heading)} query={draft.query} /></h3>{/if}
          {#if groups}<RulesSetting {draft} {spec} {groups} {takeRule} />{:else}<SettingRow {draft} {spec} {waits} {files} {documents} />{/if}
        {/each}
        {#if suppressed}<SuppressedSetting {draft} {ws} />{/if}
      {:else if draft.state !== null}
        <p class="none">{t("settings-none")}</p>
      {/if}
    </section>
  </div>
  {#if draft.elsewhere.length > 0}
    <div class="elsewhere" role="status">{@html icons.warning}<span>{t("settings-elsewhere-all", { options: { type: "List", value: draft.elsewhere.map((value) => ({ type: "Message" as const, value })) } })}</span></div>
  {/if}
  {#if draft.error}
    <div class="failed" role="alert">{@html icons.warningCircle}<Prose text={worded(draft.error)} /></div>
  {/if}
  {#snippet footer()}
    <button type="button" class="file" disabled={draft.changed} title={draft.changed ? t("settings-open-file-why") : t("settings-open-file-tip")} onclick={openFile}>{t("settings-open-file")}</button>
    <button type="button" class="btn" disabled={draft.saving} onclick={onclose}>{t("button-cancel")}</button>
    <button type="button" class="btn" disabled={!draft.changed || blocked !== null || draft.saving} title={blocked ? worded(blocked) : undefined} onclick={() => void save(false)}>{t("button-apply")}</button>
    <button type="button" class="btn pri" bind:this={ok} disabled={blocked !== null || draft.saving || draft.state === null} title={blocked ? worded(blocked) : undefined} onclick={() => void save(true)}>{t("button-ok")}</button>
  {/snippet}
</Dialog>

<style>
  .settings {
    flex: 1;
    min-height: 0;
    display: flex;
  }
  .side {
    flex: none;
    width: 230px;
    display: flex;
    flex-direction: column;
    padding: 8px 0 8px 8px;
    border-right: 1px solid var(--border);
    background: var(--bg-env);
  }
  .search {
    position: relative;
    display: flex;
    align-items: center;
    margin: 0 8px 8px 0;
    color: var(--text-faint);
  }
  .search .in {
    width: 100%;
    padding-left: 26px;
  }
  .si {
    position: absolute;
    left: 8px;
    display: inline-flex;
    pointer-events: none;
  }
  .si :global(svg) {
    width: 13px;
    height: 13px;
  }
  nav {
    flex: 1;
    min-height: 0;
    overflow: auto;
    overscroll-behavior: none;
    padding-right: 8px;
  }
  .group {
    padding: 10px 8px 3px;
    font-size: var(--size-badge);
    font-weight: 600;
    color: var(--text-faint);
  }
  .page {
    display: block;
    width: 100%;
    min-height: 26px;
    padding: 3px 8px;
    border: 0;
    border-radius: var(--radius-control);
    background: none;
    color: var(--text);
    font: inherit;
    font-size: var(--size-ui);
    text-align: left;
    cursor: pointer;
  }
  .bad {
    display: inline-flex;
    vertical-align: -2px;
    color: var(--error);
  }
  .bad :global(svg) {
    width: 13px;
    height: 13px;
  }
  .page.in-group {
    padding-left: 18px;
  }
  .page:hover {
    background: var(--bg-ref-hover);
  }
  .page.on {
    background: var(--bg-select);
  }
  .content {
    position: relative;
    flex: 1;
    min-width: 0;
    overflow: auto;
    overscroll-behavior: none;
    padding: 14px 22px 20px;
  }
  .sr {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip: rect(0 0 0 0);
  }
  h2 {
    display: flex;
    flex-wrap: wrap;
    gap: 0 5px;
    margin: 0 0 6px;
    font-size: var(--size-ui);
    font-weight: 600;
    color: var(--text-strong);
  }
  .crumb {
    color: var(--text-muted);
  }
  h3 {
    margin: 14px 0 4px;
    padding-bottom: 4px;
    border-bottom: 1px solid var(--border);
    font-size: var(--size-list);
    font-weight: 600;
    color: var(--text-muted);
  }
  .none {
    color: var(--text-faint);
  }
  .failed,
  .elsewhere {
    flex: none;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 7px 14px;
    overflow-wrap: anywhere;
  }
  .failed {
    background: var(--bg-error);
    color: var(--error-text);
  }
  .elsewhere {
    border-top: 1px solid var(--border);
    color: var(--warning-text);
  }
  .failed :global(svg),
  .elsewhere :global(svg) {
    flex: none;
    width: 14px;
    height: 14px;
  }
  .file {
    margin-right: auto;
    padding: 0 4px;
    border: 0;
    background: none;
    color: var(--link);
    font: inherit;
    font-size: var(--size-mono);
    cursor: pointer;
  }
  .file:disabled {
    color: var(--text-dim);
    cursor: default;
  }
</style>
