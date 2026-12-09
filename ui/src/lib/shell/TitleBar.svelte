<!-- Project title, menus, switcher and window controls. macOS reserves space for native traffic lights. -->
<script lang="ts">
  import type { RecentProject } from "../api/bindings";
  import { icons } from "../icons";
  import Avatar from "./Avatar.svelte";
  import Logo from "./Logo.svelte";
  import Popup from "./Popup.svelte";
  import WindowButtons from "./WindowButtons.svelte";
  import { recentEntries, type Menu, type MenuEntry } from "./menu";
  import { projectName } from "./recent";

  let {
    menus,
    project,
    current,
    name: shown,
    recent,
    onopen,
    onrecent,
    onforget,
    onclose,
  }: {
    menus: Menu[];
    /** The project of the window, as it was opened. */
    project: string | null;
    /** The entry of `recent` that is this project. */
    current: string | null;
    /** Its display name, once it is open. */
    name: string | null;
    recent: RecentProject[];
    onopen: () => void;
    onrecent: (path: string) => void;
    onforget: (path: string) => void;
    onclose: () => void;
  } = $props();

  const mac = typeof navigator !== "undefined" && /Mac/.test(navigator.userAgent);
  const name = $derived(shown ?? (project === null ? "Noesis" : projectName(project)));

  const main = $derived<MenuEntry[]>(menus.map((m) => ({ kind: "submenu", label: m.label, items: m.items })));
  const switcher = $derived<MenuEntry[]>([
    { kind: "heading", label: "Recent Projects" },
    ...recentEntries(recent, current, onrecent, onforget),
    { kind: "separator" },
    { kind: "item", label: "Open…", shortcut: "Ctrl+O", run: onopen },
    { kind: "separator" },
    { kind: "item", label: "Close Project", disabled: project === null, run: onclose },
  ]);
</script>

<header class="top" class:mac data-tauri-drag-region>
  <span class="logo"><Logo /></span>
  <Popup entries={main} label="Main Menu" width={190}>
    {#snippet button({ open, toggle })}
      <button type="button" class="ib" class:on={open} aria-label="Main Menu" title="Main Menu" aria-expanded={open} onclick={toggle}
        >{@html icons.list}</button
      >
    {/snippet}
  </Popup>
  <Popup entries={switcher} label="Projects">
    {#snippet button({ open, toggle })}
      <button type="button" class="wid" title="Switch Project" aria-expanded={open} onclick={toggle}>
        <Avatar {name} />{name}<span class="car">{@html icons.caretDown}</span>
      </button>
    {/snippet}
  </Popup>
  <span class="sp" data-tauri-drag-region></span>
  <WindowButtons />
</header>

<style>
  .top {
    flex: none;
    height: 40px;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 0 0 8px;
    overflow: hidden;
    user-select: none;
  }
  .top.mac {
    /* Room for the traffic lights. */
    padding-left: 78px;
  }
  .logo {
    display: inline-flex;
    flex: none;
    margin: 0 6px 0 4px;
  }
  .wid {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    height: 28px;
    padding: 0 8px;
    border: 0;
    background: none;
    border-radius: var(--radius-control);
    cursor: pointer;
    color: var(--text);
    font-weight: 600;
    font-size: var(--size-ui);
    white-space: nowrap;
  }
  .wid:hover,
  .wid[aria-expanded="true"] {
    background: var(--bg-ref-hover);
  }
  .car {
    display: inline-flex;
    color: var(--text-muted);
  }
  .car :global(svg) {
    width: 11px;
    height: 11px;
  }
  .sp {
    flex: 1;
    align-self: stretch;
  }
</style>
