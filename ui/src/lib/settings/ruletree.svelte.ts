// The rules as a tree of their groups in the settings dialog: which row is chosen, what the filter lets show and which
// groups are folded. It stays while the dialog is open, whatever page shows. What a row is set to is in the draft.

import { untrack } from "svelte";
import type { RuleDto, RuleGroupDto } from "../api/bindings";
import { foundIn } from "../tools/hit";
import type { SettingsDraft } from "./draft.svelte";
import { type Choice, groupOn, matching, ruleOn, RULES } from "./rules";

/** A group, or a rule below it. */
export interface RuleRow {
  key: string;
  parent: string | null;
  open: boolean;
  expandable: boolean;
  /** The group, with those of its rules that the filter lets show. */
  group: RuleGroupDto;
  rule: RuleDto | null;
}

const groupKey = (group: RuleGroupDto) => `group:${group.id}`;
const ruleKey = (id: string) => `rule:${id}`;

export class RuleTree {
  /** What is typed into the filter. */
  text = $state("");
  /** The severities to show, `Off` among them; none for all. */
  severities = $state.raw<Choice[]>([]);
  /** The row chosen last. It may not show just now. */
  private wanted = $state.raw<string | null>(null);
  /** The groups folded, and the filter they were folded under: what another one finds shows. */
  private folded = $state.raw<{ under: string; keys: string[] }>({ under: "", keys: [] });

  constructor(private draft: SettingsDraft) {}

  private spec = $derived.by(() => this.draft.spec(RULES));
  private layer = $derived.by(() => (this.spec ? this.draft.layerOf(this.spec) : "User"));
  private project = $derived.by(() => this.draft.state?.project ?? null);
  private filter = $derived.by(() => JSON.stringify([this.draft.query.trim(), this.text.trim(), this.severities]));

  /** The rules of the severities to show; `null` for all. The rules of a group turned off are off. They are looked up
   *  when the severities, the layer or the project change, not when a rule does: one just switched stays where it is. */
  private ofSeverity = $derived.by((): Set<string> | null => {
    const { severities, layer } = this;
    void this.project;
    if (severities.length === 0) return null;
    return untrack(() => {
      const shown = this.draft.ruleGroups.flatMap((group) => {
        const on = groupOn(this.draft, group, layer);
        return group.rules.filter((rule) => severities.includes(on ? ruleOn(this.draft, rule, layer) : "Off"));
      });
      return new Set(shown.map(({ id }) => id));
    });
  });

  /** The rows, of the groups and rules the search of the dialog finds. */
  readonly rows = $derived.by((): RuleRow[] => {
    const found = this.draft.shown?.rows.find(({ groups }) => groups !== null)?.groups ?? [];
    const { ofSeverity } = this;
    const folded = this.folded.under === this.filter ? this.folded.keys : [];
    return matching(found, (texts) => foundIn(texts, this.text), (key) => this.draft.spec(key)).flatMap((all) => {
      const rules = all.rules.filter(({ id }) => ofSeverity === null || ofSeverity.has(id));
      if (rules.length === 0) return [];
      const group = { ...all, rules };
      const key = groupKey(group);
      const open = !folded.includes(key);
      const below = rules.map((rule): RuleRow => ({ key: ruleKey(rule.id), parent: key, open: false, expandable: false, group, rule }));
      return [{ key, parent: null, open, expandable: true, group, rule: null }, ...(open ? below : [])];
    });
  });

  /** The row whose rule or group shows: the one chosen, for a rule in a folded group that group, else the first rule
   *  there is. */
  readonly chosen = $derived.by((): RuleRow | null => {
    const { rows, wanted } = this;
    const above = ({ group, rule }: RuleRow) => rule === null && group.rules.some(({ id }) => ruleKey(id) === wanted);
    return rows.find(({ key }) => key === wanted) ?? rows.find(above) ?? rows.find(({ rule }) => rule !== null) ?? rows[0] ?? null;
  });

  /** Whether the filter leaves something out. */
  get filtering(): boolean {
    return this.text.trim() !== "" || this.severities.length > 0;
  }

  choose(row: RuleRow) {
    this.wanted = row.key;
  }

  /** Shows the rule `id`, whatever hides it. */
  reveal(id: string) {
    this.clear();
    this.folded = { under: "", keys: [] };
    this.wanted = ruleKey(id);
  }

  clear() {
    this.text = "";
    this.severities = [];
  }

  toggleSeverity(severity: Choice) {
    this.severities = this.severities.includes(severity) ? this.severities.filter((of) => of !== severity) : [...this.severities, severity];
  }

  fold(row: RuleRow, folded: boolean) {
    const others = this.folded.under === this.filter ? this.folded.keys.filter((key) => key !== row.key) : [];
    // The rule chosen no longer shows: its group is chosen in its place.
    if (folded && this.chosen?.parent === row.key) this.wanted = row.key;
    this.folded = { under: this.filter, keys: folded ? [...others, row.key] : others };
  }
}
