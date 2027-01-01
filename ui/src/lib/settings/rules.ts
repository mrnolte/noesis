// What the settings dialog says of single rules and groups of rules: an entry of its own for each, on each layer.

import type { Message, RuleDto, RuleGroupDto, SettingLayer, SettingSpecDto, SettingValueDto, Severity } from "../api/bindings";
import { oneOf, t, worded } from "../i18n/i18n.svelte";
import { icons } from "../icons";
import { SEVERITY_ICON } from "../problems/severity";
import type { EditedLayer, SettingsDraft } from "./draft.svelte";

export const RULES = "diagnostics.rules";
export const GROUPS = "diagnostics.groups";
export const USER_RULES = "diagnostics.user_rules";

/** What a rule can be set to: a severity, or off. */
export type Choice = "Off" | Severity;
/** No entry in the project: the layers before decide. */
export const UNSET = "";
export const CHOICES: Choice[] = ["Off", "Info", "WeakWarning", "Warning", "Error"];

/** The sign of what a rule is set to: that of its problems, or that it is off. */
export const iconOf = (choice: Choice): string => (choice === "Off" ? icons.prohibit : SEVERITY_ICON[choice]);

/** An entry of the table of rules or of groups. */
export interface EntryOf {
  key: typeof RULES | typeof GROUPS;
  name: string;
}

export const ofRule = (rule: RuleDto): EntryOf => ({ key: RULES, name: rule.id });
export const ofGroup = (group: RuleGroupDto): EntryOf => ({ key: GROUPS, name: group.id });

/** The options of single rules, shown with their rule and set on the layer of the rules. */
export const OPTIONS_OF: Record<string, string[]> = { "prefix.unused": ["diagnostics.allow_unused_empty_prefix"] };

/** The options that count for a user only while the project uses personal rule settings. */
export const OF_RULES = [RULES, GROUPS, ...Object.values(OPTIONS_OF).flat()];

/** The groups with the rules `finds` finds by title, description, id, pitfall or their options; `all` of them, and those
 *  of a group it finds. */
export function matching(groups: RuleGroupDto[], finds: (texts: string[]) => boolean, specOf: (key: string) => SettingSpecDto | undefined, all = false): RuleGroupDto[] {
  const options = (rule: RuleDto) => (OPTIONS_OF[rule.id] ?? []).flatMap((key) => [key, ...[specOf(key)].flatMap((spec) => (spec ? [worded(spec.title), worded(spec.description)] : []))]);
  return groups
    .map((group) => {
      const whole = all || finds([worded(group.title)]);
      return { ...group, rules: group.rules.filter((rule) => whole || finds([worded(rule.title), worded(rule.description), rule.id, rule.pitfall ?? "", ...options(rule)])) };
    })
    .filter((group) => group.rules.length > 0);
}

/** Whether what the user sets of rules counts in the project. */
export const personal = (draft: SettingsDraft) => draft.inEffect(USER_RULES)?.value !== false;

/** The value the layers before `layer` give an entry; `null` without one. */
function before(draft: SettingsDraft, { key, name }: EntryOf, layer: EditedLayer): SettingValueDto | null {
  return layer === "Project" && personal(draft) ? draft.own(key, "User", name) : null;
}

/** Whether an entry has its value on the layer of the project from the user. */
export const fromUser = (draft: SettingsDraft, of: EntryOf, layer: EditedLayer) => draft.own(of.key, layer, of.name) === null && before(draft, of, layer) !== null;

const choice = (rule: RuleDto, value: SettingValueDto | null): Choice =>
  value?.type === "Text" ? (value.value as Severity) : value?.value === false ? "Off" : rule.severity;

/** What `rule` is set to on `layer`, its group aside. */
export const ruleOn = (draft: SettingsDraft, rule: RuleDto, layer: EditedLayer): Choice =>
  choice(rule, draft.own(RULES, layer, rule.id) ?? before(draft, ofRule(rule), layer));

/** Whether `group` is on on `layer`. */
export const groupOn = (draft: SettingsDraft, group: RuleGroupDto, layer: EditedLayer): boolean =>
  (draft.own(GROUPS, layer, group.id) ?? before(draft, ofGroup(group), layer))?.value !== false;

/** What `rule` is set to on `layer` as its field shows it: in the project also that it is not set. */
export const ruleChosen = (draft: SettingsDraft, rule: RuleDto, layer: EditedLayer): Choice | typeof UNSET =>
  layer === "Project" && draft.own(RULES, layer, rule.id) === null ? UNSET : ruleOn(draft, rule, layer);

/** What `rule` comes to in the project without an entry there. */
export const ruleBefore = (draft: SettingsDraft, rule: RuleDto): Choice => choice(rule, before(draft, ofRule(rule), "Project"));

/** Sets an entry on `layer` to `value`. The user needs none that says what Noesis does by itself (`isDefault`); the
 *  project gets one, as users may say otherwise. */
function set(draft: SettingsDraft, { key, name }: EntryOf, layer: EditedLayer, value: SettingValueDto, isDefault: boolean) {
  draft.setEntry(key, layer, name, layer === "User" && isDefault ? null : value);
}

/** Sets `rule` on `layer` to `to`. What its field shows of the file leaves the entry as it stands there, be it one that
 *  does not count. */
export function setRule(draft: SettingsDraft, rule: RuleDto, layer: EditedLayer, to: Choice | typeof UNSET) {
  const saved = draft.saved(RULES, layer, rule.id);
  const shown = layer === "Project" && saved === null ? UNSET : choice(rule, saved ?? before(draft, ofRule(rule), layer));
  if (to === shown) return draft.discard(RULES, layer, rule.id);
  if (to === UNSET) return draft.setEntry(RULES, layer, rule.id, null);
  set(draft, ofRule(rule), layer, to === "Off" ? { type: "Bool", value: false } : { type: "Text", value: to }, to === rule.severity);
}

/** Turns `rule` on or off on `layer`. Back at what it is with the files, their entry stays as it stands there, be it none
 *  or one that does not count; else on is what the rule is by itself. */
export function switchRule(draft: SettingsDraft, rule: RuleDto, layer: EditedLayer, on: boolean) {
  const saved = choice(rule, draft.saved(RULES, layer, rule.id) ?? before(draft, ofRule(rule), layer));
  if (on === (saved !== "Off")) draft.discard(RULES, layer, rule.id);
  else setRule(draft, rule, layer, on ? rule.severity : "Off");
}

/** Turns `group` on or off on `layer`. On again, an entry the file has for it stays as it stands there, unless it turns
 *  the group off. */
export function setGroup(draft: SettingsDraft, group: RuleGroupDto, layer: EditedLayer, on: boolean) {
  const saved = draft.saved(GROUPS, layer, group.id) ?? before(draft, ofGroup(group), layer);
  if (on && draft.written(GROUPS, layer, group.id) && saved?.value !== false) draft.discard(GROUPS, layer, group.id);
  else set(draft, ofGroup(group), layer, { type: "Bool", value: on }, on);
}

/** Whether `group` is on on `layer` with every rule of it turned off. */
export function noneOn(draft: SettingsDraft, group: RuleGroupDto, layer: EditedLayer): boolean {
  const rules = draft.ruleGroups.find(({ id }) => id === group.id)?.rules ?? [];
  return groupOn(draft, group, layer) && rules.length > 0 && rules.every((rule) => ruleOn(draft, rule, layer) === "Off");
}

/** The value of an entry in words. */
export function entryText(value: SettingValueDto | null, rule: RuleDto | null): string {
  if (value === null) return t("settings-rule-default");
  if (value.type === "Text") return t("settings-rule-choice", { choice: oneOf(value.value) });
  if (value.value === false) return t("settings-off");
  return rule ? t("settings-rule-choice", { choice: oneOf(rule.severity) }) : t("settings-on");
}

/** What a problem of `layer` says, with where it is. */
export function problemText(layer: SettingLayer, why: Message): string {
  return t(layer === "User" ? "settings-wrong-user" : layer === "ProjectLocal" ? "settings-wrong-local" : "settings-wrong-project", { why });
}
