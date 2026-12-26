<!--
  The rules of the diagnostics by their groups: a checkbox for each group, a severity or off for each rule. All of them
  are set on the layer chosen above; each has its own value, reset and notes. Entries of the files that name no rule or
  group follow at the end.
-->
<script lang="ts">
  import { tick, untrack } from "svelte";
  import type { Message, RuleDto, RuleGroupDto, SettingLayer, SettingSpecDto } from "../api/bindings";
  import { optionPage, rulePage } from "../docs";
  import { msg, oneOf, t, worded } from "../i18n/i18n.svelte";
  import LearnMore from "../LearnMore.svelte";
  import Hit from "../tools/Hit.svelte";
  import type { SettingsDraft } from "./draft.svelte";
  import LayerSwitch from "./LayerSwitch.svelte";
  import Note from "../shell/Note.svelte";
  import Prose from "./Prose.svelte";
  import { CHOICES, type Choice, type EntryOf, entryText, fromUser, groupOn, GROUPS, ofGroup, ofRule, personal, problemText, ruleBefore, ruleChosen, RULES, setGroup, setRule, UNSET } from "./rules";

  let {
    draft,
    spec,
    groups,
    takeRule = () => null,
  }: {
    draft: SettingsDraft;
    spec: SettingSpecDto;
    /** The groups and rules to show. */
    groups: RuleGroupDto[];
    /** The rule to go to, once. */
    takeRule?: () => string | null;
  } = $props();

  const LAYERS: SettingLayer[] = ["User", "Project", "ProjectLocal"];
  const id = $props.id();
  const layer = $derived(draft.layerOf(spec));
  const locked = $derived(draft.locked(layer));
  const others = $derived(draft.otherEntries());
  /** What is wrong with a table as a whole. */
  const whole = $derived([RULES, GROUPS].flatMap((key) => draft.problemsOf(key, null).map(({ layer, message }) => ({ key, layer, message }))));

  let root: HTMLElement | undefined = $state();

  // The group and with it the rule may be off: what turns it on is next.
  $effect(() => {
    if (draft.state === null) return;
    const rule = untrack(takeRule);
    if (rule === null) return;
    void tick().then(() => {
      const row = root?.querySelector<HTMLElement>(`[data-rule="${CSS.escape(rule)}"]`);
      const control = row?.querySelector<HTMLElement>("select:not(:disabled)") ?? row?.closest(".group")?.querySelector<HTMLElement>("input:not(:disabled)");
      row?.scrollIntoView({ block: "center" });
      (control ?? root?.closest<HTMLElement>("[role=dialog]"))?.focus({ preventScroll: true });
    });
  });

  /** Does what a button says. The button goes with it, so the focus moves to the control of its row. */
  async function act(event: MouseEvent, what: () => void) {
    const row = (event.currentTarget as HTMLElement).closest("[data-entry]");
    what();
    await tick();
    const control = row?.querySelector<HTMLElement>(":is(select, input):not(:disabled)");
    (control ?? root?.closest<HTMLElement>("[role=dialog]"))?.focus();
  }

  const choiceText = (rule: RuleDto, choice: Choice) => {
    const severity = msg("settings-rule-choice", { choice: oneOf(choice) });
    return worded(choice === rule.severity ? msg("settings-rule-is-default", { severity }) : severity);
  };
</script>

{#snippet resetHere(of: EntryOf, title: Message)}
  {#if draft.locked("ProjectLocal") === null}<button type="button" class="act" aria-label={t("settings-reset-local-named", { option: title })} onclick={(e) => act(e, () => draft.setEntry(of.key, "ProjectLocal", of.name, null))}>{t("settings-reset")}</button>{/if}
{/snippet}

{#snippet notes(of: EntryOf, title: Message, rule: RuleDto | null)}
  {@const local = draft.own(of.key, "ProjectLocal", of.name)}
  {@const saved = draft.saved(of.key, "ProjectLocal", of.name)}
  {#each draft.problemsOf(of.key, of.name) as problem, at (at)}
    <Note kind="error"><Prose text={problemText(problem.layer, draft.named(problem.message))} />{#if problem.layer === "ProjectLocal" && local === null}{@render resetHere(of, title)}{/if}</Note>
  {/each}
  {#if local !== null}
    <Note kind="warn">
      <span>{t("settings-only-here", { value: entryText(local, rule) })}</span>
      {@render resetHere(of, title)}
    </Note>
  {:else if draft.editedEntry(of.key, "ProjectLocal", of.name)}
    <Note>
      <span>{saved === null ? t("settings-invalid-goes") : t("settings-here-goes", { value: entryText(saved, rule) })}</span>
      <button type="button" class="act" aria-label={t("settings-keep-local-named", { option: title })} onclick={(e) => act(e, () => draft.discard(of.key, "ProjectLocal", of.name))}>{t("settings-keep")}</button>
    </Note>
  {/if}
  {#if layer === "User" && draft.own(of.key, "Project", of.name) !== null}
    <Note>{t("settings-project-uses", { value: entryText(draft.own(of.key, "Project", of.name), rule) })}</Note>
  {/if}
  {#if locked === null && draft.changedElsewhere(of.key, layer, of.name)}
    <Note kind="warn" icon={false}>
      <span>{t("settings-elsewhere", { value: entryText(draft.saved(of.key, layer, of.name), rule) })}</span>
      <button type="button" class="act" onclick={(e) => act(e, () => draft.discard(of.key, layer, of.name))}>{t("settings-take-over")}</button>
    </Note>
  {/if}
  {#if locked === null && draft.resettable(of.key, layer, of.name)}
    <Note>
      {#if draft.own(of.key, layer, of.name) !== null}<span>{t(layer === "User" ? "settings-set-by-user" : "settings-set-in-project")}</span>{/if}
      <button type="button" class="act" title={t("settings-reset-tip")} aria-label={t("settings-reset-named", { option: title })} onclick={(e) => act(e, () => draft.setEntry(of.key, layer, of.name, null))}>{t("settings-reset")}</button>
    </Note>
  {:else if fromUser(draft, of, layer)}
    <Note>{t("settings-from-user")}</Note>
  {/if}
{/snippet}

<div class="rules" data-key={spec.key} bind:this={root}>
  <div class="head">
    <span class="title" id="{id}-title"><Hit text={worded(spec.title)} query={draft.query} /></span>
    <LayerSwitch {draft} title={spec.title} {layer} edited={(of) => draft.editedAny([RULES, GROUPS], of)} onchoose={(of) => draft.chooseLayer(spec, of)} />
  </div>
  <div class="about">
    <Prose text={worded(spec.description)} query={draft.query} />
    <span id="{id}-groups"><Prose text={worded(draft.description(GROUPS))} query={draft.query} /></span>
    <LearnMore href={optionPage(spec.key)} topic={spec.title} onfail={(err) => draft.report(err)} />
    {#if locked}
      <Note>
        <Prose text={worded(draft.named(locked))} />
        {#if draft.editedAny([RULES, GROUPS], layer)}<button type="button" class="act" onclick={(e) => act(e, () => draft.discardAny([RULES, GROUPS], layer))}>{t("settings-discard")}</button>{/if}
      </Note>
    {/if}
    {#if layer === "User" && !personal(draft)}<Note kind="warn">{t("settings-rules-not-used")}</Note>{/if}
    {#each whole as { key, layer: of, message } (`${key} ${of}`)}
      <Note kind="error">
        <Prose text={problemText(of, draft.named(message))} />
        {#if draft.locked(of) === null}<button type="button" class="act" onclick={(e) => act(e, () => draft.setEntry(key, of, null, null))}>{t("settings-reset")}</button>{/if}
      </Note>
    {/each}
  </div>
  {#each groups as group (group.id)}
    {@const on = groupOn(draft, group, layer)}
    <div class="group" role="group" aria-label={worded(group.title)}>
      <div class="group-head" data-entry={group.id}>
        <label class="check">
          <input type="checkbox" checked={on} disabled={locked !== null} aria-describedby="{id}-groups {id}-{group.id}-about" onchange={(e) => setGroup(draft, group, layer, e.currentTarget.checked)} />
          <span><Hit text={worded(group.title)} query={draft.query} /></span>
        </label>
        <div class="about under" id="{id}-{group.id}-about">
          {#if !on}<Note id="{id}-{group.id}-off">{t("settings-group-off")}</Note>{/if}
          {@render notes(ofGroup(group), group.title, null)}
        </div>
      </div>
      {#each group.rules as rule (rule.id)}
        {@const field = `${id}-${rule.id}`}
        <div class="rule" class:off={!on || locked !== null} data-entry={rule.id} data-rule={rule.id}>
          <div class="line">
            <label for={field}><Hit text={worded(rule.title)} query={draft.query} /></label>
            <select
              class="in"
              id={field}
              value={ruleChosen(draft, rule, layer)}
              disabled={!on || locked !== null}
              title={on ? undefined : t("settings-group-off")}
              aria-describedby="{on ? '' : `${id}-${group.id}-off `}{field}-says {field}-about"
              onchange={(e) => setRule(draft, rule, layer, e.currentTarget.value as Choice | typeof UNSET)}
            >
              {#if layer === "Project"}<option value={UNSET}>{t("settings-rule-unset", { severity: msg("settings-rule-choice", { choice: oneOf(ruleBefore(draft, rule)) }) })}</option>{/if}
              {#each CHOICES as choice (choice)}<option value={choice}>{choiceText(rule, choice)}</option>{/each}
            </select>
          </div>
          <div class="about">
            <span id="{field}-says"><Prose text={worded(rule.description)} query={draft.query} /></span>
            <LearnMore href={rulePage(rule.id)} topic={rule.title} onfail={(err) => draft.report(err)} />
            <div id="{field}-about">
              <div class="key"><Hit text={rule.pitfall ? `${rule.id} · ${rule.pitfall}` : rule.id} query={draft.query} /></div>
              {@render notes(ofRule(rule), rule.title, rule)}
            </div>
          </div>
        </div>
      {/each}
    </div>
  {/each}
  {#if others.length > 0}
    <div class="group" role="group" aria-label={t("settings-rules-other")}>
      <div class="group-head other">{t("settings-rules-other")}</div>
      {#each others as of (`${of.key} ${of.name}`)}
        <div class="rule" data-entry={of.name}>
          <code>{of.name}</code>
          <div class="about">
            {#each LAYERS.filter((of_) => draft.resettable(of.key, of_, of.name)) as at (at)}
              {@const problem = draft.problemsOf(of.key, of.name).find((problem) => problem.layer === at)}
              <Note kind={problem ? "error" : null}>
                <Prose text={problem ? problemText(at, draft.named(problem.message)) : entryText(draft.own(of.key, at, of.name), null)} />
                {#if draft.locked(at) === null}<button type="button" class="act" aria-label={t("settings-reset-named", { option: of.name })} onclick={(e) => act(e, () => draft.setEntry(of.key, at, of.name, null))}>{t("settings-reset")}</button>{/if}
              </Note>
            {/each}
          </div>
        </div>
      {/each}
    </div>
  {/if}
</div>

<style>
  .rules {
    padding: 7px 0;
  }
  .head,
  .line {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    min-height: 26px;
  }
  .title {
    flex: 1;
    min-width: 0;
    font-weight: 600;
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
  .group {
    margin-top: 14px;
  }
  .group-head {
    padding-bottom: 4px;
    border-bottom: 1px solid var(--border);
    font-weight: 600;
  }
  .group-head .about {
    font-weight: normal;
  }
  .check {
    display: flex;
    align-items: flex-start;
    gap: 8px;
  }
  .check input {
    flex: none;
    width: 14px;
    height: 14px;
    margin: 3px 0 0;
    accent-color: var(--accent);
  }
  .rule {
    padding: 7px 0 7px 22px;
  }
  .line label {
    flex: 1;
    min-width: 0;
    padding-top: 3px;
    overflow-wrap: anywhere;
    hyphens: auto;
  }
  .rule.off label {
    color: var(--text-faint);
  }
  select.in {
    flex: 0 0 210px;
  }
  .key,
  code {
    font-family: var(--font-mono);
    font-size: var(--size-small);
    overflow-wrap: anywhere;
  }
</style>
