<!--
  One option of the settings dialog: its title and description, the control of its kind and, where there is something to
  say, where its value comes from, what is wrong with it and what it risks.
-->
<script lang="ts">
  import { tick } from "svelte";
  import type { SettingLayer, SettingSpecDto, SettingValueDto, Theme } from "../api/bindings";
  import { optionPage } from "../docs";
  import { t, worded } from "../i18n/i18n.svelte";
  import LearnMore from "../LearnMore.svelte";
  import Hit from "../tools/Hit.svelte";
  import { hitRange } from "../tools/hit";
  import { isNamed, type SettingsDraft, valueText } from "./draft.svelte";
  import LayerSwitch from "./LayerSwitch.svelte";
  import ListSetting from "./ListSetting.svelte";
  import Note from "../shell/Note.svelte";
  import Prose from "./Prose.svelte";
  import { problemText } from "./rules";
  import TargetsSetting from "./TargetsSetting.svelte";
  import ThemeCards from "./ThemeCards.svelte";

  let { draft, spec, waits = null, files = [], documents = [] }: { draft: SettingsDraft; spec: SettingSpecDto; waits?: SettingSpecDto | null; files?: string[]; documents?: string[] } = $props();

  /** The kinds whose control stands below the title, in the width of the row. */
  const WIDE = ["theme", "text-list", "text-map", "files", "languages", "names", "namespaces", "first-ids", "kind-cases", "kind-ontologies", "targets"];
  const THEMES: Theme[] = ["System", "Dark", "Light"];
  const id = $props.id();
  /** The description and the notes, without the link between them. */
  const about = `${id}-says ${id}-about`;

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
  /** What only counts on this computer, as set and as the file says, unless the row is about it. */
  const local = $derived(layer === "ProjectLocal" ? null : draft.own(spec.key, "ProjectLocal"));
  const savedLocal = $derived(draft.savedLocal(spec.key));
  /** Entry by entry, each with notes of its own. */
  const single = $derived(spec.kind === "targets");
  const problems = $derived(single ? draft.problemsOf(spec.key, null) : draft.problemsLeft(spec.key, layer));
  const risky = $derived(spec.warning !== null && JSON.stringify(spec.warning.value) === JSON.stringify(value) ? spec.warning.message : null);
  const byKey = $derived(hitRange(spec.key, draft.query) !== null && hitRange(title, draft.query) === null);

  const set = (next: SettingValueDto) => draft.set(spec, layer, next);

  let row: HTMLElement | undefined = $state();
  /** Does what a button of the row says. The button goes with it, so the focus moves to the control. */
  async function act(what: () => void) {
    what();
    await tick();
    const control = row?.querySelector<HTMLElement>(":is([role=radio][aria-checked=true], input[type=radio]:checked, input:not([type=radio]), select, .add, .targets button):not(:disabled)");
    (control ?? row?.closest<HTMLElement>("[role=dialog]"))?.focus();
  }
  /** Whether what the file of `of` says of the option can only be removed, by a note. */
  const stray = (of: SettingLayer) => !layers.some((layer) => layer === of) && ((of === "ProjectLocal" && local === null) || of === "Project");
  const themeOf = (name: SettingValueDto | null) => THEMES.find((theme) => theme.toLowerCase() === name?.value) ?? "System";
</script>

{#snippet resetOn(of: SettingLayer)}
  {#if draft.locked(of) === null}<button type="button" class="act" aria-label={t(of === "Project" ? "settings-reset-project-named" : "settings-reset-local-named", { option: spec.title })} onclick={() => act(() => draft.setEntry(spec.key, of, null, null))}>{t("settings-reset")}</button>{/if}
{/snippet}

{#snippet goes(of: SettingLayer, says: string)}
  <Note>
    <span>{says}</span>
    <button type="button" class="act" aria-label={t(of === "Project" ? "settings-keep-project-named" : "settings-keep-local-named", { option: spec.title })} onclick={() => act(() => draft.discard(spec.key, of))}>{t("settings-keep")}</button>
  </Note>
{/snippet}

{#snippet label()}<Hit text={title} query={draft.query} />{/snippet}

<div class="set" class:off data-key={spec.key} bind:this={row}>
  <div class="line">
    {#if spec.kind === "bool"}
      <label class="check">
        <input
          type="checkbox"
          checked={value?.value === true}
          disabled={off}
          aria-describedby={about}
          onchange={(e) => set({ type: "Bool", value: e.currentTarget.checked })}
        />
        <span>{@render label()}</span>
      </label>
    {:else if WIDE.includes(spec.kind)}
      <span class="themes" id="{id}-title">{@render label()}</span>
    {:else if spec.kind === "choice" && spec.choices.length <= 3}
      <span class="name" id="{id}-title">{@render label()}</span>
      <div class="radios" role="radiogroup" aria-labelledby="{id}-title" aria-describedby={about}>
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
        aria-describedby={about}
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
          aria-describedby={about}
          oninput={(e) => draft.type(spec, layer, e.currentTarget.value)}
          onblur={() => draft.typed()}
        />
        {#if spec.named && isNamed(spec, value)}<span class="unit">{worded(spec.named.label)}</span>{:else if spec.unit}<span class="unit">{worded(spec.unit)}</span>{/if}
      </span>
    {/if}
    {#if draft.isOfRule(spec)}
      <!-- Set on the layer of the rules. -->
    {:else if layers.length > 1}
      <LayerSwitch {draft} title={spec.title} {layer} edited={(of) => draft.edited(spec.key, of)} onchoose={(of) => draft.chooseLayer(spec, of)} />
    {:else if layer === "Project"}
      <span class="only" title={t("settings-for-project-tip")}>{t("settings-project-only")}</span>
    {:else if layer === "ProjectLocal"}
      <span class="only" title={t("settings-for-here-tip")}>{t("settings-here-only")}</span>
    {/if}
  </div>
  {#if spec.kind === "theme"}<ThemeCards value={themeOf(value)} disabled={off} describedby={about} onchange={(theme) => set({ type: "Text", value: theme.toLowerCase() })} />{/if}
  {#if spec.kind === "targets"}
    <TargetsSetting {draft} {documents} disabled={off} labelledby="{id}-title" describedby={about} />
  {:else if WIDE.includes(spec.kind) && spec.kind !== "theme"}
    {#key layer}<ListSetting {draft} {spec} {layer} {files} disabled={off} labelledby="{id}-title" describedby={about} />{/key}
  {/if}
  <div class="about" class:under={spec.kind === "bool"}>
    <div class="says"><span id="{id}-says"><Prose text={description} query={draft.query} /></span> <LearnMore href={optionPage(spec.key)} topic={spec.title} onfail={(err) => draft.report(err)} /></div>
    <div id="{id}-about">
      {#if byKey}<div class="key"><Hit text={spec.key} query={draft.query} /></div>{/if}
      {#if locked}
        <Note>
          <Prose text={worded(draft.named(locked))} />
          {#if draft.edited(spec.key, layer)}<button type="button" class="act" onclick={() => act(() => draft.discard(spec.key, layer))}>{t("settings-discard")}</button>{/if}
        </Note>
      {/if}
      {#if layer === "User" && !draft.ofUser(spec.key)}<Note kind="warn">{t("settings-rules-not-used")}</Note>{/if}
      {#if waits}<Note>{t("settings-waits", { option: waits.title })}</Note>{/if}
      {#if wrong}<Note kind="error"><Prose text={worded(draft.named(wrong))} /></Note>{/if}
      {#if risky}<Note kind="warn"><span>{worded(risky)}</span></Note>{/if}
      {#each problems as problem, at (at)}
        <Note kind="error"><Prose text={problemText(problem.layer, draft.named(problem.message))} />{#if stray(problem.layer)}{@render resetOn(problem.layer)}{/if}</Note>
      {/each}
      {#if local !== null}
        <Note kind="warn">
          <span>{t("settings-only-here", { value: valueText(spec, local) })}</span>
          {@render resetOn("ProjectLocal")}
        </Note>
      {:else if layer !== "ProjectLocal" && draft.edited(spec.key, "ProjectLocal")}
        {@render goes("ProjectLocal", savedLocal === null ? t("settings-invalid-goes") : t("settings-here-goes", { value: valueText(spec, savedLocal) }))}
      {/if}
      {#if stray("Project") && draft.edited(spec.key, "Project")}{@render goes("Project", t("settings-stray-goes"))}{/if}
      {#if spec.applies === "restart"}<Note>{t("settings-restart")}</Note>{/if}
      {#if project}<Note>{t("settings-project-uses", { value: valueText(spec, project) })}</Note>{/if}
      {#if locked === null && !single && draft.changedElsewhere(spec.key, layer)}
        <Note kind="warn" icon={false}>
          <span>{t("settings-elsewhere", { value: valueText(spec, draft.savedOf(spec, layer)) })}</span>
          <button type="button" class="act" onclick={() => act(() => draft.discard(spec.key, layer))}>{t("settings-take-over")}</button>
        </Note>
      {/if}
      {#if locked === null && !single && draft.resettable(spec.key, layer)}
        <Note>
          {#if own}<span>{t({ User: "settings-set-by-user" as const, Project: "settings-set-in-project" as const, ProjectLocal: "settings-set-here" as const }[layer])}</span>{/if}
          <button type="button" class="act" title={t("settings-reset-tip")} aria-label={t("settings-reset-named", { option: spec.title })} onclick={() => act(() => draft.reset(spec, layer))}>{t("settings-reset")}</button>
        </Note>
      {:else if layer === "Project" && layers.length > 1 && draft.ofUser(spec.key) && draft.own(spec.key, "User") !== null}
        <Note>{t("settings-from-user")}</Note>
      {/if}
    </div>
  </div>
</div>

<style>
  .set {
    padding: 7px 0;
  }
  /* In a narrow dialog what sets the layer goes below the control. */
  .line {
    display: flex;
    flex-wrap: wrap;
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
    flex: 1 1 160px;
    min-width: 0;
    padding-top: 3px;
  }
  .radios .check {
    flex: none;
  }
  .check input {
    flex: none;
    width: 14px;
    height: 14px;
    margin: 3px 0 0;
    accent-color: var(--accent);
  }
  .radios {
    flex: 1 1 160px;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .field {
    flex: 1 1 160px;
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
    flex: 1 1 160px;
    max-width: 320px;
  }
  .unit {
    color: var(--text-faint);
    font-size: var(--size-list);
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
</style>
