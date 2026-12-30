<!--
  The rules of the diagnostics: on the left the tree of their groups, where they are turned on and off, on the right what
  there is to say of the row chosen, with the severity, an example and the options of a rule. All of them are set on the
  layer chosen above. Entries of the files that name no rule or group follow at the end.
-->
<script lang="ts">
  import { tick, untrack } from "svelte";
  import type { Message, RuleDto, SettingLayer, SettingSpecDto } from "../api/bindings";
  import { optionPage, rulePage } from "../docs";
  import { msg, oneOf, t, worded } from "../i18n/i18n.svelte";
  import LearnMore from "../LearnMore.svelte";
  import { overlayScroll } from "../scroll/overlay";
  import Hit from "../tools/Hit.svelte";
  import type { SettingsDraft } from "./draft.svelte";
  import LayerSwitch from "./LayerSwitch.svelte";
  import Note from "../shell/Note.svelte";
  import Prose from "./Prose.svelte";
  import RulesTree from "./RulesTree.svelte";
  import SettingRow from "./SettingRow.svelte";
  import { CHOICES, type Choice, type EntryOf, entryText, fromUser, groupOn, GROUPS, ofGroup, ofRule, OF_RULES, OPTIONS_OF, personal, problemText, ruleBefore, ruleChosen, RULES, setGroup, setRule, UNSET } from "./rules";

  let {
    draft,
    spec,
    takeRule = () => null,
  }: {
    draft: SettingsDraft;
    spec: SettingSpecDto;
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

  const tree = $derived(draft.ruleTree);
  const chosen = $derived(tree.chosen);

  let root: HTMLElement | undefined = $state();

  /** The first control of the rule chosen: its severity, or what turns its group on. */
  const control = () => root?.querySelector<HTMLElement>(".detail :is(select, .on):not(:disabled)");

  $effect(() => {
    if (draft.state === null) return;
    const rule = untrack(takeRule);
    if (rule === null) return;
    tree.reveal(rule);
    void tick().then(() => {
      root?.querySelector(".panes")?.scrollIntoView({ block: "center" });
      (control() ?? root?.closest<HTMLElement>("[role=dialog]"))?.focus({ preventScroll: true });
    });
  });

  /** Does what a button says. The button goes with it, so the focus moves to the control of what it is about. */
  async function act(event: MouseEvent, what: () => void) {
    const row = (event.currentTarget as HTMLElement).closest("[data-entry]");
    const inDetail = row?.closest(".detail") != null;
    what();
    await tick();
    const next = row?.querySelector<HTMLElement>(":is(select, input):not(:disabled)") ?? (inDetail ? root?.querySelector<HTMLElement>("[role=tree]") : null);
    (next ?? root?.closest<HTMLElement>("[role=dialog]"))?.focus();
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
    <span class="title"><Hit text={worded(spec.title)} query={draft.query} /></span>
    <LayerSwitch {draft} title={spec.title} {layer} edited={(of) => draft.editedAny(OF_RULES, of)} onchoose={(of) => draft.chooseLayer(spec, of)} />
  </div>
  <div class="about">
    <Prose text={worded(spec.description)} query={draft.query} />
    <LearnMore href={optionPage(spec.key)} topic={spec.title} onfail={(err) => draft.report(err)} />
    {#if locked}
      <Note>
        <Prose text={worded(draft.named(locked))} />
        {#if draft.editedAny(OF_RULES, layer)}<button type="button" class="act" onclick={(e) => act(e, () => draft.discardAny(OF_RULES, layer))}>{t("settings-discard")}</button>{/if}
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
  <div class="panes">
    <RulesTree {draft} {layer} locked={locked !== null} onenter={() => control()?.focus()} />
    <!-- Made anew for each row: another rule shows from its top. -->
    {#key chosen?.key}
      <div class="detail" use:overlayScroll>
        {#if chosen?.rule}
          {@const { group, rule } = chosen}
          {@const on = groupOn(draft, group, layer)}
          {@const field = `${id}-field`}
          <div data-entry={rule.id} data-rule={rule.id}>
            <div class="name">{worded(rule.title)}</div>
            {#if !on}
              <Note>
                <span id="{id}-off">{t("settings-group-off")}</span>
                {#if locked === null}<button type="button" class="act on" onclick={(e) => act(e, () => setGroup(draft, group, layer, true))}>{t("settings-group-turn-on")}</button>{/if}
              </Note>
            {/if}
            <div class="line">
              <label for={field}>{t("settings-rule-severity")}</label>
              <select
                class="in"
                id={field}
                value={ruleChosen(draft, rule, layer)}
                disabled={!on || locked !== null}
                title={on ? undefined : t("settings-group-off")}
                aria-describedby="{on ? '' : `${id}-off `}{field}-says {field}-about"
                onchange={(e) => setRule(draft, rule, layer, e.currentTarget.value as Choice | typeof UNSET)}
              >
                {#if layer === "Project"}<option value={UNSET}>{t("settings-rule-unset", { severity: msg("settings-rule-choice", { choice: oneOf(ruleBefore(draft, rule)) }) })}</option>{/if}
                {#each CHOICES as choice (choice)}<option value={choice}>{choiceText(rule, choice)}</option>{/each}
              </select>
            </div>
            <div class="about">
              <div id="{field}-about">{@render notes(ofRule(rule), rule.title, rule)}</div>
              <p id="{field}-says"><Prose text={worded(rule.description)} query={draft.query} /></p>
              {#if rule.why}<p><Prose text={worded(rule.why)} /></p>{/if}
              <LearnMore href={rulePage(rule.id)} topic={rule.title} onfail={(err) => draft.report(err)} />
            </div>
            {#if rule.example}
              <div class="sub" id="{id}-example">{t("settings-rule-example")}</div>
              <!-- svelte-ignore a11y_no_noninteractive_tabindex (a long line scrolls, also with the keys) -->
              <pre role="region" aria-labelledby="{id}-example" lang="en" tabindex="0">{rule.example}</pre>
            {/if}
            {#each OPTIONS_OF[rule.id] ?? [] as key (key)}
              {@const option = draft.spec(key)}
              {#if option}<SettingRow {draft} spec={option} />{/if}
            {/each}
            <div class="key"><Hit text={rule.pitfall ? `${rule.id} · ${rule.pitfall}` : rule.id} query={draft.query} /></div>
          </div>
        {:else if chosen}
          {@const { group } = chosen}
          <div data-entry={group.id}>
            <div class="name">{worded(group.title)}</div>
            <div class="about">
              {#if !groupOn(draft, group, layer)}
                <Note>
                  <span>{t("settings-group-off")}</span>
                  {#if locked === null}<button type="button" class="act on" onclick={(e) => act(e, () => setGroup(draft, group, layer, true))}>{t("settings-group-turn-on")}</button>{/if}
                </Note>
              {/if}
              {@render notes(ofGroup(group), group.title, null)}
              <p><Prose text={worded(draft.description(GROUPS))} query={draft.query} /></p>
            </div>
          </div>
        {/if}
      </div>
    {/key}
  </div>
  {#if others.length > 0}
    <div class="others" role="group" aria-label={t("settings-rules-other")}>
      <div class="others-head">{t("settings-rules-other")}</div>
      {#each others as of (`${of.key} ${of.name}`)}
        <div class="other" data-entry={of.name}>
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
  /* Side by side, each scrolling by itself; one below the other in a narrow dialog. */
  .panes {
    display: flex;
    flex-wrap: wrap;
    margin-top: 8px;
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    overflow: hidden;
  }
  .detail {
    flex: 1 1 280px;
    min-width: 0;
    height: 380px;
    overflow: auto;
    overscroll-behavior: none;
    padding: 8px 12px 12px;
  }
  .name {
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .detail .line {
    align-items: center;
    margin-top: 6px;
  }
  select.in {
    flex: 0 1 210px;
  }
  p {
    margin: 6px 0;
  }
  .sub {
    margin-top: 10px;
    font-size: var(--size-list);
    font-weight: 600;
    color: var(--text-muted);
  }
  pre {
    margin: 4px 0 8px;
    padding: 6px 8px;
    overflow-x: auto;
    overscroll-behavior: none;
    border-radius: var(--radius-control);
    background: var(--bg-env);
    color: var(--text);
    font-family: var(--font-mono);
    font-size: var(--size-small);
    line-height: 1.5;
  }
  pre:focus-visible {
    outline: 2px solid var(--focus);
    outline-offset: -2px;
  }
  /* Notes above one another, each with its button. */
  .detail :global(.act) {
    min-height: 24px;
  }
  .others {
    margin-top: 14px;
  }
  .others-head {
    padding-bottom: 4px;
    border-bottom: 1px solid var(--border);
    font-weight: 600;
  }
  .other {
    padding: 7px 0 7px 22px;
  }
  .key,
  code {
    font-family: var(--font-mono);
    font-size: var(--size-small);
    overflow-wrap: anywhere;
  }
  .key {
    margin-top: 8px;
    color: var(--text-faint);
  }
</style>
