<!--
  The tree of the rules by their groups, with a filter by words and by severity. A row is chosen to read of it, by a
  click or the arrow keys; its box, a click on it or the space bar turns it on or off. Neither does the other.
-->
<script lang="ts">
  import { tick } from "svelte";
  import { msg, oneOf, t, worded } from "../i18n/i18n.svelte";
  import { icons } from "../icons";
  import { holdFocus } from "../list/focus";
  import { placesOf, rowId, treeItem } from "../list/treeitem";
  import { SEVERITIES, SEVERITY_ICON } from "../problems/severity";
  import { overlayScroll } from "../scroll/overlay";
  import { composing, plainEnter } from "../shell/keys";
  import Hit from "../tools/Hit.svelte";
  import { treeKey } from "../tools/treekeys";
  import { type EditedLayer, type SettingsDraft, valueText } from "./draft.svelte";
  import { type Choice, entryText, groupOn, noneOn, ofGroup, ofRule, OPTIONS_OF, problemText, ruleOn, setGroup, switchRule } from "./rules";
  import type { RuleRow } from "./ruletree.svelte";

  let {
    draft,
    layer,
    locked,
    onenter,
  }: {
    draft: SettingsDraft;
    /** The layer the rules are set on. */
    layer: EditedLayer;
    /** Whether nothing can be set on it. */
    locked: boolean;
    /** Enter on a rule: to its first control. */
    onenter: () => void;
  } = $props();

  const CHOICES: Choice[] = [...SEVERITIES, "Off"];
  const iconOf = (choice: Choice) => (choice === "Off" ? icons.prohibit : SEVERITY_ICON[choice]);
  const nameOf = (choice: Choice) => t("settings-rule-choice", { choice: oneOf(choice) });

  const uid = $props.id();
  const tree = $derived(draft.ruleTree);
  const rows = $derived(tree.rows);
  const chosen = $derived(tree.chosen);
  const places = $derived(placesOf(rows));
  let field: HTMLInputElement | undefined = $state();
  let list: HTMLElement | undefined = $state();

  const isOn = ({ group, rule }: RuleRow) => (rule ? ruleOn(draft, rule, layer) !== "Off" : groupOn(draft, group, layer));
  /** Whether a row can be turned on or off: a rule only while its group is on. */
  const fixed = ({ group, rule }: RuleRow) => locked || (rule !== null && !groupOn(draft, group, layer));

  function turn(row: RuleRow, on: boolean) {
    if (fixed(row)) return;
    if (row.rule) switchRule(draft, row.rule, layer, on);
    else setGroup(draft, row.group, layer, on);
  }

  /** What only shows once the row is chosen and yet should be known before: what is wrong with it, then what sets it
   *  otherwise. */
  function markOf({ group, rule }: RuleRow): { kind: "error" | "warn"; text: string } | null {
    const { key, name } = rule ? ofRule(rule) : ofGroup(group);
    const options = rule ? (OPTIONS_OF[rule.id] ?? []) : [];
    const wrong = [...draft.problemsOf(key, name), ...options.flatMap((option) => draft.problemsLeft(option, layer))][0];
    if (wrong) return { kind: "error", text: problemText(wrong.layer, draft.named(wrong.message)) };
    if (!locked && draft.changedElsewhere(key, layer, name)) return { kind: "warn", text: t("settings-elsewhere", { value: entryText(draft.saved(key, layer, name), rule) }) };
    const option = locked ? undefined : options.flatMap((of) => draft.spec(of) ?? []).find((of) => draft.changedElsewhere(of.key, layer));
    if (option) return { kind: "warn", text: t("settings-elsewhere", { value: valueText(option, draft.savedOf(option, layer)) }) };
    const local = draft.own(key, "ProjectLocal", name);
    return local === null ? null : { kind: "warn", text: t("settings-only-here", { value: entryText(local, rule) }) };
  }

  /** The id of the text that says why a rule cannot be turned on, or that a group that is on checks nothing. */
  function aboutOf({ group, rule }: RuleRow): string | undefined {
    if (rule !== null) return groupOn(draft, group, layer) ? undefined : `${uid}-group-off`;
    return noneOn(draft, group, layer) ? `${uid}-none-on` : undefined;
  }

  async function choose(row: RuleRow) {
    tree.choose(row);
    await tick();
    list?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" });
  }

  function onkeydown(event: KeyboardEvent) {
    if (chosen === null) return;
    if (event.key === " " && !event.ctrlKey && !event.metaKey && !event.altKey) {
      event.preventDefault();
      if (!event.repeat) turn(chosen, !isOn(chosen));
      return;
    }
    const intent = treeKey(event, rows, rows.indexOf(chosen));
    if (!intent || intent.type === "menu") return;
    event.preventDefault();
    const row = rows[intent.index];
    if (intent.type === "select") void choose(row);
    else if (intent.type === "expand") tree.fold(row, false);
    else if (intent.type === "collapse") tree.fold(row, true);
    else if (row.rule) onenter();
    else tree.fold(row, row.open);
  }

  /** Enter and Down go on to what is found, if anything is; Escape clears the text before it closes the dialog. */
  function onfilterkey(event: KeyboardEvent) {
    if (composing(event)) return;
    if (event.key === "Escape" && tree.text !== "") tree.text = "";
    else if (plainEnter(event) || event.key === "ArrowDown") {
      if (rows.length > 0) list?.focus();
    } else return;
    event.preventDefault();
  }

  function clear() {
    tree.clear();
    field?.focus();
  }
</script>

<div class="side">
  <div class="filter">
    <input class="in" bind:this={field} bind:value={tree.text} placeholder={t("settings-rules-filter")} aria-label={t("settings-rules-filter")} spellcheck="false" autocomplete="off" onkeydown={onfilterkey} />
    <span class="sevs" role="group" aria-label={t("settings-rules-severities")}>
      {#each CHOICES as choice (choice)}
        {@const on = tree.severities.includes(choice)}
        <button type="button" class="ib sm s-{choice}" class:on aria-pressed={on} aria-label={nameOf(choice)} title={t("settings-rules-only", { severity: msg("settings-rule-choice", { choice: oneOf(choice) }) })} onclick={() => tree.toggleSeverity(choice)}>{@html iconOf(choice)}</button>
      {/each}
    </span>
  </div>
  <div role="status">{#if rows.length === 0 && tree.filtering}<div class="none">{t("settings-rules-none")}</div>{/if}</div>
  <div
    class="tree"
    role="tree"
    aria-label={t("settings-rules-tree")}
    aria-activedescendant={chosen ? rowId(uid, chosen.key) : undefined}
    tabindex="0"
    bind:this={list}
    use:overlayScroll
    use:holdFocus
    {onkeydown}
  >
    {#each rows as row (row.key)}
      {@const { group, rule } = row}
      {@const on = isOn(row)}
      {@const mark = markOf(row)}
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_interactive_supports_focus (the tree has the focus and the keys) -->
      <div
        class="row"
        class:group={rule === null}
        class:sel={row === chosen}
        class:off={!on || (rule !== null && !groupOn(draft, group, layer))}
        {...treeItem(uid, row.key, { level: rule ? 2 : 1, place: places.get(row.key), selected: row === chosen, open: row.expandable ? row.open : undefined })}
        aria-checked={on}
        aria-disabled={fixed(row) || undefined}
        aria-describedby={aboutOf(row)}
        onclick={() => tree.choose(row)}
      >
        {#if row.expandable}
          <span class="fold" aria-hidden="true" onclick={(e) => (e.stopPropagation(), tree.fold(row, row.open))}><span class="car" class:rot={row.open}>{@html icons.caretRight}</span></span>
        {/if}
        <input type="checkbox" tabindex="-1" aria-hidden="true" checked={on} disabled={fixed(row)} onclick={(e) => (e.stopPropagation(), list?.focus({ preventScroll: true }))} onchange={(e) => turn(row, e.currentTarget.checked)} />
        {#if rule}
          {@const choice = ruleOn(draft, rule, layer)}
          <span class="sev s-{choice}" role="img" aria-label={nameOf(choice)} title={nameOf(choice)}>{@html iconOf(choice)}</span>
        {/if}
        <span class="name"><Hit text={worded((rule ?? group).title)} query={tree.text.trim() === "" ? draft.query : tree.text} /></span>
        {#if mark}<span class="mark {mark.kind}" role="img" aria-label={mark.text} title={mark.text}>{@html mark.kind === "error" ? icons.warningCircle : icons.warning}</span>{/if}
      </div>
    {/each}
  </div>
  <span id="{uid}-group-off" hidden>{t("settings-group-off")}</span>
  <span id="{uid}-none-on" hidden>{t("settings-group-none-on")}</span>
  {#if rows.length === 0 && tree.filtering}<button type="button" class="btn all" onclick={clear}>{t("show-everything")}</button>{/if}
</div>

<style>
  .side {
    flex: 1 1 230px;
    min-width: 0;
    height: 380px;
    display: flex;
    flex-direction: column;
    border-right: 1px solid var(--border);
  }
  .filter {
    flex: none;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px;
    padding: 6px;
    border-bottom: 1px solid var(--border);
  }
  .filter .in {
    flex: 1 1 100px;
  }
  .sevs {
    display: inline-flex;
    flex: none;
  }
  .sevs .ib {
    width: 24px;
    height: 24px;
  }
  .tree {
    flex: 1;
    min-height: 0;
    overflow: auto;
    overscroll-behavior: none;
    padding: 4px 0;
    outline: none;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 6px;
    min-height: var(--tree-row);
    /* Under the name of its group, right of the group's box. */
    padding: 2px 12px 2px 46px;
    font-size: var(--size-ui);
    cursor: default;
  }
  .row.group {
    padding-left: 4px;
    font-weight: 600;
  }
  .row:hover {
    background: var(--hover-tint);
  }
  .row.sel {
    background: var(--bg-select);
  }
  .tree:focus-within .row.sel {
    box-shadow: inset 0 0 0 1px var(--focus);
    border-radius: var(--radius-small);
  }
  .fold {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    width: 16px;
    height: 20px;
    color: var(--text-muted);
    cursor: pointer;
  }
  .car {
    display: inline-flex;
    transition: transform 0.2s ease;
  }
  .car.rot {
    transform: rotate(90deg);
  }
  .car :global(svg) {
    width: 10px;
    height: 10px;
  }
  input[type="checkbox"] {
    flex: none;
    width: 14px;
    height: 14px;
    margin: 0;
    accent-color: var(--accent);
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
    line-height: 1.3;
  }
  .row.off .name {
    color: var(--text-faint);
  }
  .sev,
  .mark {
    display: inline-flex;
    flex: none;
  }
  :is(.sev, .mark) :global(svg) {
    width: 13px;
    height: 13px;
  }
  .s-Error,
  .mark.error {
    color: var(--error);
  }
  .s-Warning {
    color: var(--squiggle-warning);
  }
  .s-WeakWarning {
    color: var(--squiggle-weak);
  }
  .s-Info,
  .s-Off {
    color: var(--text-muted);
  }
  .mark.warn {
    color: var(--warning-text);
  }
  .none {
    padding: 20px 12px 8px;
    color: var(--text-faint);
    font-size: var(--size-small);
    text-align: center;
  }
  .all {
    align-self: center;
    margin-bottom: 12px;
  }
</style>
