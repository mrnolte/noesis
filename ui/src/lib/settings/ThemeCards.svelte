<!-- The themes as cards with a small picture each, and whether the app follows the system. -->
<script lang="ts">
  import type { Message, Theme } from "../api/bindings";
  import { msg, t, worded } from "../i18n/i18n.svelte";

  let {
    value,
    disabled = false,
    describedby,
    onchange,
  }: {
    value: Theme;
    disabled?: boolean;
    /** The id of what is said about the choice. */
    describedby?: string;
    onchange: (theme: Theme) => void;
  } = $props();

  const themes: { theme: Theme; title: Message; light: boolean }[] = [
    { theme: "Dark", title: msg("theme-dark"), light: false },
    { theme: "Light", title: msg("theme-light"), light: true },
  ];
</script>

<div class="thcs" role="radiogroup" aria-label={t("welcome-theme")} aria-describedby={describedby}>
  {#each themes as choice (choice.theme)}
    <button
      type="button"
      class="thc"
      class:on={value === choice.theme}
      role="radio"
      aria-checked={value === choice.theme}
      title={t("welcome-use-theme", { theme: choice.title })}
      {disabled}
      onclick={() => onchange(choice.theme)}
    >
      <span class="thp" class:thp-l={choice.light} class:thp-d={!choice.light}><i></i><b></b><em></em><u></u></span>
      <span class="tht">{worded(choice.title)}</span>
    </button>
  {/each}
</div>
<label class="sync">
  <input type="checkbox" checked={value === "System"} {disabled} aria-describedby={describedby} onchange={(e) => onchange(e.currentTarget.checked ? "System" : "Dark")} />
  {t("theme-system")}
</label>

<style>
  .thcs {
    display: flex;
    gap: 12px;
    flex-wrap: wrap;
  }
  .thc {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 6px;
    border: 1px solid var(--border-field);
    border-radius: var(--radius-popup);
    background: none;
    cursor: pointer;
    color: var(--text);
  }
  .thc:hover {
    border-color: var(--border-field-hover);
  }
  .thc.on {
    border-color: var(--focus);
    box-shadow: 0 0 0 1px var(--focus);
  }
  /* The edge has the color of the focus, which shows inside it. */
  .thc.on:focus-visible {
    outline-offset: -4px;
  }
  .tht {
    font-size: var(--size-mono);
    text-align: left;
    padding: 0 2px;
  }
  /* The theme previews show the other theme too: fixed colors, not tokens. */
  .thp {
    position: relative;
    display: block;
    width: 168px;
    height: 100px;
    border-radius: var(--radius-control);
    overflow: hidden;
  }
  .thp i,
  .thp b,
  .thp em,
  .thp u {
    position: absolute;
    border-radius: var(--radius-pill);
  }
  .thp i {
    left: 6px;
    top: 14px;
    width: 42px;
    bottom: 6px;
  }
  .thp b {
    left: 52px;
    top: 14px;
    right: 6px;
    bottom: 6px;
  }
  .thp em {
    left: 60px;
    top: 24px;
    width: 70px;
    height: 5px;
    border-radius: 2px;
  }
  .thp u {
    left: 60px;
    top: 36px;
    width: 90px;
    height: 5px;
    border-radius: 2px;
  }
  .thp-d {
    background: #26282c;
  }
  .thp-d i,
  .thp-d b {
    background: #191a1c;
  }
  .thp-d em {
    background: #d9a04a;
  }
  .thp-d u {
    background: #6a6e76;
  }
  .thp-l {
    background: #eceef1;
    box-shadow: inset 0 0 0 1px #d3d5da;
  }
  .thp-l i,
  .thp-l b {
    background: #fff;
  }
  .thp-l em {
    background: #82591c;
  }
  .thp-l u {
    background: #b9bcc2;
  }
  .sync {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: 14px;
    color: var(--text-soft);
  }
  .thc:disabled {
    opacity: 0.5;
    cursor: default;
  }
</style>
