<!--
  Welcome window without a core: recent-project search, native opening and theme selection.
  Opening creates a project window; the native shell hides Welcome when that window is ready.
-->
<script lang="ts">
  import { open as openAction } from "../lib/actions/file";
  import { dispatch } from "../lib/actions/keymap";
  import { actionTip } from "../lib/actions/menus";
  import { app } from "../lib/actions/platform.svelte";
  import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
  import { onMount } from "svelte";
  import { commands, events, type Message, type RecentProject, type Theme } from "../lib/api/bindings";
  import { call, messageOf } from "../lib/api/core";
  import { docsHome } from "../lib/docs";
  import { t, worded } from "../lib/i18n/i18n.svelte";
  import { icons } from "../lib/icons";
  import { overlayScroll } from "../lib/scroll/overlay";
  import Avatar from "../lib/shell/Avatar.svelte";
  import Logo from "../lib/shell/Logo.svelte";
  import WindowButtons from "../lib/shell/WindowButtons.svelte";
  import { composing, plainEnter } from "../lib/shell/keys";
  import { openDialogWords } from "../lib/shell/opendialog";
  import { firstOpenable, matching } from "../lib/shell/recent";
  import { ago } from "../lib/time";
  import Hit from "../lib/tools/Hit.svelte";
  import ThemeCards from "../lib/settings/ThemeCards.svelte";
  import { changeUiSetting, uiSettings } from "../lib/settings.svelte";

  type Page = "projects" | "customize";

  let page: Page = $state("projects");
  let query = $state("");
  let recent: RecentProject[] = $state([]);
  /** Whether a change of the recent projects was heard: newer than an answer still on its way. */
  let recentHeard = false;
  const theme: Theme = $derived(uiSettings.current?.theme ?? "System");
  let error = $state<Message | null>(null);
  const shown = $derived(matching(recent, query));
  const mac = $derived(app.info.platform === "macos");
  const website = $derived(docsHome());

  async function refresh() {
    // First, on its own: the window stays until this is read.
    error = await commands.welcomeError().catch(() => null);
    recentHeard = false;
    try {
      const list = (await commands.recentProjects()) ?? [];
      if (!recentHeard) recent = list;
    } catch {
      // Without the list the welcome window shows none.
    }
  }

  async function open(project: RecentProject | null) {
    if (project === null || project.missing) return;
    await openPath(project.path);
  }

  async function openPath(path: string) {
    error = null;
    try {
      await call(commands.openFromWelcome(path));
    } catch (err) {
      error = messageOf(err);
    }
  }

  async function choose() {
    try {
      const path = await call(commands.chooseProject(openDialogWords(t("open-dialog-title"))));
      if (path !== null) await openPath(path);
    } catch (err) {
      error = messageOf(err);
    }
  }

  async function learn(page: string) {
    error = null;
    try {
      await call(commands.openLink(page));
    } catch (err) {
      error = messageOf(err);
    }
  }

  async function chooseTheme(chosen: Theme) {
    error = null;
    try {
      await changeUiSetting({ theme: chosen });
    } catch (err) {
      error = messageOf(err);
    }
  }

  function onsearchkey(event: KeyboardEvent) {
    if (composing(event)) return;
    if (plainEnter(event)) {
      event.preventDefault();
      void open(firstOpenable(shown));
    } else if (event.key === "Escape" && query !== "") {
      event.preventDefault();
      query = "";
    }
  }

  /** The screenshot sequence: this window, then the project opens from here. */
  async function screenshots() {
    const path = await commands.screenshotProject().catch(() => null);
    if (!path) return;
    // Loaded only when the sequence plays.
    const { shoot } = await import("../lib/shell/screenshot");
    await shoot("welcome");
    await openPath(path);
  }

  onMount(() => {
    const window = getCurrentWebviewWindow();
    const listening = [
      events.recentChangedEvent(window).listen(({ payload }) => {
        recentHeard = true;
        recent = payload;
      }),
      events.welcomeShownEvent(window).listen(() => void refresh()),
    ];
    void refresh();
    void commands.ready().catch(() => {});
    void screenshots();
    return () => {
      for (const l of listening) void l.then((stop) => stop()).catch(() => {});
    };
  });
</script>

<svelte:window
  onkeydown={(event) => dispatch(event, "app", () => ({ open: () => void choose() }), [openAction])}
/>

{#snippet failure()}
  {#if error}
    <div class="err" role="alert">
      <span>{worded(error)}</span>
      <button type="button" class="ib sm" title={t("button-dismiss")} aria-label={t("button-dismiss")} onclick={() => (error = null)}>{@html icons.x}</button>
    </div>
  {/if}
{/snippet}

<div class="wwin" role="dialog" aria-label={t("welcome")}>
  <header class="top" class:mac data-tauri-drag-region>
    <span class="wtitle" data-tauri-drag-region>{t("welcome-title")}</span>
    <span class="sp" data-tauri-drag-region></span>
    <WindowButtons maximize={false} />
  </header>
  <div class="wbody">
    <nav class="wnav" aria-label={t("welcome-sections")}>
      <div class="wapp">
        <Logo size={36} />
        <span><span class="wname">Noesis</span><span class="wver">{app.info.version}</span></span>
      </div>
      <button type="button" class="wn" class:on={page === "projects"} onclick={() => (page = "projects")}>{t("title-projects")}</button>
      <button type="button" class="wn" class:on={page === "customize"} onclick={() => (page = "customize")}>{t("welcome-customize")}</button>
      {#if website !== null}<button type="button" class="wn" title={website} onclick={() => void learn(website)}>{t("welcome-learn")}</button>{/if}
      <span class="sp"></span>
      <button type="button" class="ib" aria-label={t("welcome-customize")} title={t("welcome-customize")} onclick={() => (page = "customize")}>{@html icons.gear}</button>
    </nav>
    <section class="wmain">
      {#if page === "projects"}
        <div class="wbar">
          <label class="wsearch">
            <span class="sr">{t("welcome-search")}</span>
            <span class="si" aria-hidden="true">{@html icons.magnifyingGlass}</span>
            <!-- svelte-ignore a11y_autofocus -->
            <input class="in" placeholder={t("welcome-search")} bind:value={query} onkeydown={onsearchkey} autofocus />
          </label>
          <button type="button" class="btn" title={actionTip(openAction, t("welcome-open-tip"))} onclick={() => void choose()}>{t("action-open")}</button>
        </div>
        {@render failure()}
        <div class="wlist" role="list" use:overlayScroll>
          {#each shown as project (project.path)}
            {@const name = project.name}
            <div class="wrow" role="listitem">
              <button
                type="button"
                class="wproj"
                class:missing={project.missing}
                aria-disabled={project.missing ? "true" : undefined}
                title={project.missing ? t("welcome-missing", { name: project.path }) : t("open-something", { name })}
                onclick={() => void open(project)}
              >
                <Avatar {name} size="lg" />
                <span class="wpt"><span class="wpn"><Hit text={name} {query} /></span><span class="wpp"><Hit text={project.path} {query} /></span></span>
                <span class="wpw">{project.missing ? t("not-found") : ago(project.opened_ms)}</span>
              </button>
              <button
                type="button"
                class="ib sm forget"
                aria-label={t("welcome-remove-named", { name })}
                title={t("welcome-remove")}
                onclick={() => void commands.forgetRecent(project.path)}>{@html icons.x}</button
              >
            </div>
          {:else}
            <div class="none">{recent.length === 0 ? t("why-no-recent-projects") : t("welcome-no-match")}</div>
          {/each}
        </div>
      {:else}
        {@render failure()}
        <div class="wpad">
          <div class="dhead">{t("welcome-color-theme")}</div>
          <ThemeCards value={theme} onchange={(chosen) => void chooseTheme(chosen)} />
        </div>
      {/if}
    </section>
  </div>
</div>

<style>
  :global(#app) {
    height: 100%;
  }
  .wwin {
    height: 100%;
    display: flex;
    flex-direction: column;
    background: var(--bg-env);
  }
  .top {
    flex: none;
    height: 40px;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 0 0 8px;
    user-select: none;
  }
  .top.mac {
    padding-left: 78px;
  }
  .sp {
    flex: 1;
    align-self: stretch;
  }
  .wtitle {
    font-size: var(--size-ui);
    color: var(--text-muted);
    padding-left: 4px;
  }
  .wbody {
    flex: 1;
    min-height: 0;
    display: flex;
    gap: 6px;
    padding: 0 6px 6px;
  }
  .wnav {
    width: 220px;
    flex: none;
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 10px 8px 8px;
  }
  .wapp {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 6px 6px 16px;
  }
  .wname {
    display: block;
    font-weight: 600;
    font-size: 14px;
  }
  .wver {
    display: block;
    font-size: var(--size-list);
    color: var(--text-faint);
  }
  .wn {
    height: 30px;
    border: 0;
    background: none;
    border-radius: var(--radius-control);
    text-align: left;
    padding: 0 10px;
    cursor: pointer;
    font-size: var(--size-ui);
    color: var(--text);
  }
  .wn:hover {
    background: var(--hover-tint);
  }
  .wn.on {
    background: var(--bg-select);
  }
  .wmain {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    background: var(--bg-island);
    border-radius: var(--radius-island);
    overflow: hidden;
  }
  .wbar {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 14px 16px 10px;
  }
  .wsearch {
    flex: 1;
    position: relative;
    display: flex;
    align-items: center;
    color: var(--text-faint);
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
  .wsearch .in {
    flex: 1;
    padding-left: 26px;
    height: 28px;
  }
  .err {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 0 16px 8px;
    padding: 6px 10px;
    border-radius: var(--radius-control);
    background: var(--bg-error);
    color: var(--error-text);
  }
  .err span {
    flex: 1;
    overflow-wrap: anywhere;
  }
  .wlist {
    flex: 1;
    min-height: 0;
    overflow: auto;
    overscroll-behavior: none;
    padding: 0 8px 8px;
  }
  /* The row: the project, then its own column for „Remove from Recent Projects“, so that the button never covers the
     path. The whole row shows the hover. */
  .wrow {
    display: flex;
    align-items: center;
    gap: 4px;
    padding-right: 6px;
    border-radius: var(--radius-control);
  }
  .wrow:hover {
    background: var(--bg-select);
  }
  .wrow:has(.wproj.missing):hover {
    background: var(--hover-tint);
  }
  .wproj {
    display: flex;
    align-items: center;
    gap: 12px;
    flex: 1;
    min-width: 0;
    padding: 7px 4px 7px 10px;
    border: 0;
    background: none;
    border-radius: var(--radius-control);
    cursor: pointer;
    text-align: left;
    color: var(--text);
  }
  .wproj:focus-visible {
    background: var(--bg-select);
  }
  .wproj.missing {
    cursor: default;
    color: var(--text-faint);
  }
  .wpt {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .wpn {
    font-weight: 600;
    font-size: var(--size-ui);
  }
  .wpp {
    font-size: var(--size-list);
    color: var(--text-faint);
    font-family: var(--font-mono);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .wpw {
    font-size: var(--size-list);
    color: var(--text-faint);
    white-space: nowrap;
  }
  .forget {
    opacity: 0;
    transition: opacity 160ms;
  }
  .wrow:hover .forget,
  .forget:focus-visible {
    opacity: 1;
  }
  .none {
    min-height: 120px;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-faint);
  }
  .wpad {
    padding: 4px 20px 16px;
  }
  .dhead {
    font-size: var(--size-list);
    font-weight: 600;
    color: var(--text-muted);
    margin: 16px 0 8px;
    padding-bottom: 4px;
    border-bottom: 1px solid var(--border);
  }
</style>
