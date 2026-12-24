<!--
  One option of the settings dialog: its title and description, the control of its kind and, where there is something to
  say, where its value comes from, what is wrong with it and what it risks.
-->
<script lang="ts">
  import { tick } from "svelte";
  import type { SettingSpecDto, SettingValueDto, Theme } from "../api/bindings";
  import { t, worded } from "../i18n/i18n.svelte";
  import { icons } from "../icons";
  import Hit from "../tools/Hit.svelte";
  import { hitRange } from "../tools/hit";
  import { type EditedLayer, type SettingsDraft, valueText } from "./draft.svelte";
  import ListSetting from "./ListSetting.svelte";
  import Prose from "./Prose.svelte";
  import ThemeCards from "./ThemeCards.svelte";

  let { draft, spec, waits = null, files = [] }: { draft: SettingsDraft; spec: SettingSpecDto; waits?: SettingSpecDto | null; files?: string[] } = $props();

  /** The kinds whose control stands below the title, in the width of the row. */
  const WIDE = ["theme", "text-list", "text-map", "languages", "names", "namespaces"];
  const THEMES: Theme[] = ["System", "Dark", "Light"];
  const id = $props.id();

  const layers = $derived(draft.layersOf(spec));
  const layer = $derived(draft.layerOf(spec));
  const locked = $derived(draft.locked(layer));
  const off = $derived(locked !== null || waits !== null);
  const value = $derived(draft.valueOn(spec, layer));
  const title = $derived(worded(spec.title));
  const description = $derived(worded(spec.description));
  const wrong = $derived(draft.wrong(spec.key, layer));
  const own = $derived(draft.own(spec.key, layer) !== null);
  const project = $derived(layer === "User" && layers.includes("Project") ? draft.own(spec.key, "Project") : null);
  const risky = $derived(spec.warning !== null && JSON.stringify(spec.warning.value) === JSON.stringify(value) ? spec.warning.message : null);
  const byKey = $derived(hitRange(spec.key, draft.query) !== null && hitRange(title, draft.query) === null);

  const set = (next: SettingValueDto) => draft.set(spec, layer, next);

  let row: HTMLElement | undefined = $state();
  /** Does what a button of the row says. The button goes with it, so the focus moves to the control. */
  async function act(what: () => void) {
    what();
    await tick();
    const control = row?.querySelector<HTMLElement>(":is([role=radio][aria-checked=true], input[type=radio]:checked, input:not([type=radio]), select, .add):not(:disabled)");
    (control ?? row?.closest<HTMLElement>("[role=dialog]"))?.focus();
  }
  const themeOf = (name: SettingValueDto | null) => THEMES.find((theme) => theme.toLowerCase() === name?.value) ?? "System";
</script>

{#snippet label()}<Hit text={title} query={draft.query} />{/snippet}

<div class="set" class:off data-key={spec.key} bind:this={row}>
  <div class="line">
    {#if spec.kind === "bool"}
      <label class="check">
        <input
          type="checkbox"
          checked={value?.value === true}
          disabled={off}
          aria-describedby="{id}-about"
          onchange={(e) => set({ type: "Bool", value: e.currentTarget.checked })}
        />
        <span>{@render label()}</span>
      </label>
    {:else if WIDE.includes(spec.kind)}
      <span class="themes" id="{id}-title">{@render label()}</span>
    {:else if spec.kind === "choice" && spec.choices.length <= 3}
      <span class="name" id="{id}-title">{@render label()}</span>
      <div class="radios" role="radiogroup" aria-labelledby="{id}-title" aria-describedby="{id}-about">
        {#each spec.choices as choice (choice.value)}
          <label class="check">
            <input
              type="radio"
              name={id}
              checked={value?.value === choice.value}
              disabled={off}
              onchange={() => set({ type: "Text", value: choice.value })}
            />
            <span><Hit text={worded(choice.label)} query={draft.query} /></span>
          </label>
        {/each}
      </div>
    {:else if spec.kind === "choice"}
      <label class="name" for="{id}-field">{@render label()}</label>
      <select
        class="in"
        id="{id}-field"
        value={value?.value}
        disabled={off}
        aria-describedby="{id}-about"
        onchange={(e) => set({ type: "Text", value: e.currentTarget.value })}
      >
        {#each spec.choices as choice (choice.value)}<option value={choice.value}>{worded(choice.label)}</option>{/each}
      </select>
    {:else}
      <label class="name" for="{id}-field">{@render label()}</label>
      <span class="field">
        <input
          class="in"
          class:num={spec.kind !== "text"}
          class:bad={wrong !== null}
          id="{id}-field"
          value={draft.text(spec, layer)}
          inputmode={spec.kind === "text" ? undefined : "numeric"}
          spellcheck="false"
          autocomplete="off"
          disabled={off}
          aria-invalid={wrong !== null}
          aria-describedby="{id}-about"
          oninput={(e) => draft.type(spec, layer, e.currentTarget.value)}
          onblur={() => draft.typed()}
        />
        {#if spec.unit}<span class="unit">{worded(spec.unit)}</span>{/if}
      </span>
    {/if}
    {#if layers.length > 1}
      <span class="layers" role="group" aria-label={t("settings-layer", { option: spec.title })}>
        {#each [["User", t("settings-for-me"), t("settings-for-me-tip")], ["Project", t("settings-for-project"), t("settings-for-project-tip")]] as [of, name, tip] (of)}
          {@const why = draft.locked(of as EditedLayer)}
          <button
            type="button"
            class:on={layer === of}
            aria-pressed={layer === of}
            disabled={why !== null && layer !== of && !draft.edited(spec.key, of as EditedLayer)}
            title={why ? worded(why) : tip}
            onclick={() => draft.chooseLayer(spec, of as EditedLayer)}>{name}</button
          >
        {/each}
      </span>
    {:else if layer === "Project"}
      <span class="only" title={t("settings-for-project-tip")}>{t("settings-project-only")}</span>
    {/if}
  </div>
  {#if spec.kind === "theme"}<ThemeCards value={themeOf(value)} disabled={off} describedby="{id}-about" onchange={(theme) => set({ type: "Text", value: theme.toLowerCase() })} />{/if}
  {#if WIDE.includes(spec.kind) && spec.kind !== "theme"}
    {#key layer}<ListSetting {draft} {spec} {layer} {files} disabled={off} labelledby="{id}-title" describedby="{id}-about" />{/key}
  {/if}
  <div class="about" class:under={spec.kind === "bool"} id="{id}-about">
    <div class="says"><Prose text={description} query={draft.query} /></div>
    {#if byKey}<div class="key"><Hit text={spec.key} query={draft.query} /></div>{/if}
    {#if locked}
      <div class="note">
        <Prose text={worded(draft.named(locked))} />
        {#if draft.edited(spec.key, layer)}<button type="button" class="act" onclick={() => act(() => draft.discard(spec.key, layer))}>{t("settings-discard")}</button>{/if}
      </div>
    {/if}
    {#if waits}<div class="note">{t("settings-waits", { option: waits.title })}</div>{/if}
    {#if wrong}<div class="note error">{@html icons.warningCircle}<Prose text={worded(draft.named(wrong))} /></div>{/if}
    {#if risky}<div class="note warn">{@html icons.warning}<span>{worded(risky)}</span></div>{/if}
    {#each draft.problemsLeft(spec.key, layer) as problem, at (at)}
      <div class="note error">{@html icons.warningCircle}<Prose text={t(problem.layer === "User" ? "settings-wrong-user" : "settings-wrong-project", { why: draft.named(problem.message) })} /></div>
    {/each}
    {#if spec.applies === "restart"}<div class="note">{t("settings-restart")}</div>{/if}
    {#if project}<div class="note">{t("settings-project-uses", { value: valueText(spec, project) })}</div>{/if}
    {#if locked === null && draft.changedElsewhere(spec.key, layer)}
      <div class="note warn">
        <span>{t("settings-elsewhere", { value: valueText(spec, draft.saved(spec, layer)) })}</span>
        <button type="button" class="act" onclick={() => act(() => draft.discard(spec.key, layer))}>{t("settings-take-over")}</button>
      </div>
    {/if}
    {#if locked === null && draft.resettable(spec.key, layer)}
      <div class="note">
        {#if own}<span>{t(layer === "User" ? "settings-set-by-user" : "settings-set-in-project")}</span>{/if}
        <button type="button" class="act" title={t("settings-reset-tip")} aria-label={t("settings-reset-named", { option: spec.title })} onclick={() => act(() => draft.reset(spec, layer))}>{t("settings-reset")}</button>
      </div>
    {:else if layer === "Project" && layers.length > 1 && draft.own(spec.key, "User") !== null}
      <div class="note">{t("settings-from-user")}</div>
    {/if}
  </div>
</div>

<style>
  .set {
    padding: 7px 0;
  }
  .line {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    min-height: 26px;
  }
  .name {
    flex: 0 0 210px;
    padding-top: 3px;
    overflow-wrap: anywhere;
    hyphens: auto;
  }
  .set.off :is(.name, .check, .themes) {
    color: var(--text-faint);
  }
  .themes {
    flex: 1;
    min-width: 0;
    font-weight: 600;
  }
  .check {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    flex: 1;
    min-width: 0;
    padding-top: 3px;
  }
  .check input {
    flex: none;
    width: 14px;
    height: 14px;
    margin: 3px 0 0;
    accent-color: var(--accent);
  }
  .radios {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .field {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .field .in {
    flex: 1;
  }
  .field .num {
    flex: 0 0 90px;
    font-family: var(--font-mono);
  }
  .in.bad {
    border-color: var(--error);
  }
  select.in {
    flex: 1;
    max-width: 320px;
  }
  .unit {
    color: var(--text-faint);
    font-size: var(--size-list);
  }
  .layers {
    flex: none;
    display: inline-flex;
    border: 1px solid var(--border-field);
    border-radius: var(--radius-control);
    overflow: hidden;
  }
  .layers button {
    height: 22px;
    padding: 0 8px;
    border: 0;
    background: none;
    color: var(--text-muted);
    font: inherit;
    font-size: var(--size-small);
    cursor: pointer;
  }
  .layers button + button {
    border-left: 1px solid var(--border-field);
  }
  .layers button:hover:not(:disabled) {
    background: var(--hover-tint);
  }
  .layers button.on {
    background: var(--bg-select);
    color: var(--text);
  }
  .layers button:disabled {
    opacity: 0.5;
    cursor: default;
  }
  .layers button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .only {
    flex: none;
    padding: 1px 7px;
    border: 1px solid var(--border-pill);
    border-radius: var(--radius-pill);
    background: var(--bg-pill);
    color: var(--text-muted);
    font-size: var(--size-small);
  }
  .about {
    margin-top: 2px;
    font-size: var(--size-list);
    line-height: 1.4;
    color: var(--text-faint);
  }
  .about.under {
    padding-left: 22px;
  }
  .key {
    font-family: var(--font-mono);
    font-size: var(--size-small);
  }
  .note {
    display: flex;
    align-items: baseline;
    gap: 6px;
    margin-top: 3px;
    color: var(--text-muted);
    overflow-wrap: anywhere;
  }
  .note :global(svg) {
    flex: none;
    align-self: center;
    width: 13px;
    height: 13px;
  }
  .note.error {
    color: var(--error-text);
  }
  .note.warn {
    color: var(--warning-text);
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
</style>
