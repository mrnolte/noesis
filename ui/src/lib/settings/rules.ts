// What the settings dialog says of single rules and groups of rules: an entry of its own for each, on each layer.

import type { Message, RuleDto, RuleGroupDto, SettingLayer, SettingValueDto, Severity } from "../api/bindings";
import { oneOf, t } from "../i18n/i18n.svelte";
import type { EditedLayer, SettingsDraft } from "./draft.svelte";

export const RULES = "diagnostics.rules";
export const GROUPS = "diagnostics.groups";
const USER_RULES = "diagnostics.user_rules";

/** What a rule can be set to: a severity, or off. */
export type Choice = "Off" | Severity;
export const CHOICES: Choice[] = ["Off", "Info", "WeakWarning", "Warning", "Error"];

/** An entry of the table of rules or of groups. */
export interface EntryOf {
  key: typeof RULES | typeof GROUPS;
  name: string;
}

export const ofRule = (rule: RuleDto): EntryOf => ({ key: RULES, name: rule.id });
export const ofGroup = (group: RuleGroupDto): EntryOf => ({ key: GROUPS, name: group.id });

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

/** Sets an entry on `layer` to `value`. The user needs none that says what Noesis does by itself (`isDefault`). One of
 *  the project stays then, as users may say otherwise; only back to what counts without it, it gets none. */
function set(draft: SettingsDraft, { key, name }: EntryOf, layer: EditedLayer, value: SettingValueDto, isDefault: boolean, asBefore: boolean) {
  const none = layer === "User" ? isDefault : asBefore && draft.saved(key, layer, name) === null;
  draft.setEntry(key, layer, name, none ? null : value);
}

export function setRule(draft: SettingsDraft, rule: RuleDto, layer: EditedLayer, to: Choice) {
  const value: SettingValueDto = to === "Off" ? { type: "Bool", value: false } : { type: "Text", value: to };
  set(draft, ofRule(rule), layer, value, to === rule.severity, to === choice(rule, before(draft, ofRule(rule), layer)));
}

export function setGroup(draft: SettingsDraft, group: RuleGroupDto, layer: EditedLayer, on: boolean) {
  set(draft, ofGroup(group), layer, { type: "Bool", value: on }, on, on === (before(draft, ofGroup(group), layer)?.value !== false));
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
