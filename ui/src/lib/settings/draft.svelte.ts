// The settings dialog without its elements: what the settings files say, what is changed in the dialog and not saved
// yet, and the search. Of the changes only the difference to the files is kept, for each layer and option, or entry of a
// table of rules or groups or of the language targets.

import { type Arg, commands, type Message, type RuleGroupDto, type SettingCheckDto, type SettingFaultDto, type SettingLayer, type SettingSpecDto, type SettingsPageDto, type SettingsStateDto, type SettingStateDto, type SettingValueDto, type TargetSide } from "../api/bindings";
import { call, messageOf } from "../api/core";
import { Requests } from "../async/requests";
import { SvelteMap } from "svelte/reactivity";
import { foreign, msg, t, worded } from "../i18n/i18n.svelte";
import { foundIn, hitRange } from "../tools/hit";
import { alike } from "../row/targets";
import { entriesText } from "./entries";
import { type EntryOf, GROUPS, matching, OF_RULES, personal, RULES, USER_RULES } from "./rules";
import { RuleTree } from "./ruletree.svelte";
import { Suppressed } from "./suppressed.svelte";
import { changeOfSides, SIDES, sidesOf, type Targets, TARGETS, targetsWords } from "./targets";

/** The layers a row of the dialog shows. */
export type EditedLayer = Extract<SettingLayer, "User" | "Project" | "ProjectLocal">;

/** A change of one option, or of one entry of it, on one layer. */
interface Edit {
  key: string;
  /** The rule, the group or the file of targets; `null` for the option as a whole. */
  entry: string | null;
  layer: SettingLayer;
  /** The value to set, of targets the sides changed; `null` removes the entry. */
  value: SettingValueDto | null;
  /** What was typed into its field if that is no value (`wrong`). */
  typed: string | null;
  /** Why the value cannot be saved. */
  wrong: Message | null;
  /** A text, list or table as the files would give it, as the core says; `null` before it answers. */
  normal: SettingValueDto | null;
  /** What does not fit in a text, list or table, as the core said last. */
  faults: SettingFaultDto[];
  /** What the file said when the change began (`stand`); of targets, for each side by itself (`sideStand`). */
  began: string | Partial<Record<TargetSide, string>>;
}

/** An option on the page shown. */
export interface Row {
  spec: SettingSpecDto;
  /** The heading of its section where the option is the first of it shown. */
  heading: Message | null;
  /** The option that must be on for this one to count, if it is off. */
  waits: SettingSpecDto | null;
  /** The rules shown, by their groups, if it is the option of the rules. */
  groups: RuleGroupDto[] | null;
}

/** A page with what the search finds on it. */
export interface PageHits {
  page: SettingsPageDto;
  rows: Row[];
  /** Whether it shows the suppressions of the project. */
  suppressed: boolean;
}

/** The layers with files. */
const LAYERS: SettingLayer[] = ["User", "Project", "ProjectLocal"];

const isShared = (layer: SettingLayer): layer is "User" | "Project" => layer === "User" || layer === "Project";
const idOf = (key: string, layer: SettingLayer, entry: string | null = null) => (entry === null ? `${layer} ${key}` : `${layer} ${key} ${entry}`);
const same = (a: SettingValueDto | null, b: SettingValueDto | null) => JSON.stringify(a) === JSON.stringify(b);

export class SettingsDraft {
  /** What the settings files say; `null` until the first answer. */
  state = $state.raw<SettingsStateDto | null>(null);
  private specs = $state.raw(new Map<string, SettingSpecDto>());
  private pages = $state.raw<SettingsPageDto[]>([]);
  private catalog = $state.raw<RuleGroupDto[]>([]);
  /** The suppressions of the project. */
  readonly suppressed = new Suppressed();
  /** What shows of the rules: the row chosen, the filter and the groups folded. */
  readonly ruleTree = new RuleTree(this);
  private edits = new SvelteMap<string, Edit>();
  /** The layer each row shows, from the first reading on: what the files say later moves no row to another. */
  private layers = new SvelteMap<string, EditedLayer>();
  /** The text in the field being typed into, until it is left: what it means may read otherwise (nothing typed means
   *  the value without an entry). */
  private typing = $state.raw<{ id: string; text: string } | null>(null);
  /** What is searched for. */
  query = $state("");
  /** The page chosen; without hits of the search another one shows (`page`). */
  chosen = $state<string | null>(null);
  /** Whether the changes are on their way. */
  saving = $state(false);
  /** Why the settings could not be read. */
  private unread = $state.raw<Message | null>(null);
  /** Why the last save failed, until the next one. */
  private unsaved = $state.raw<Message | null>(null);
  private requests = new Requests();
  /** The reading asked for last. */
  private reading: Promise<void> = Promise.resolve();

  private states = $derived(new Map((this.state?.options ?? []).map((option) => [option.key, option])));

  /** Reads the settings again; changes that are in the files now are none any more. */
  load(): Promise<void> {
    return (this.reading = this.read());
  }

  private async read(): Promise<void> {
    const ticket = this.requests.next();
    try {
      if (this.pages.length === 0) {
        const [options, pages, catalog] = await Promise.all([commands.settingsSchema(), commands.settingsPages(), commands.ruleCatalog()]);
        this.specs = new Map(options.map((spec) => [spec.key, spec]));
        this.pages = pages;
        this.catalog = catalog;
      }
      const state = await call(commands.settingsState());
      if (!ticket.current) return;
      this.unread = null;
      this.take(state);
    } catch (err) {
      if (ticket.current) this.unread = messageOf(err);
    }
  }

  /** Tells of a failed question about the settings, until they are read again. */
  report(err: unknown) {
    this.unread = messageOf(err);
  }

  /** Why the settings could not be saved or read. */
  get error(): Message | null {
    const why = this.unsaved ?? this.unread;
    return why && this.named(why);
  }

  private take(state: SettingsStateDto) {
    const first = this.state === null;
    const other = !first && this.state?.project !== state.project;
    this.state = state;
    if (other) {
      this.typing = null;
      this.suppressed.clear();
    }
    for (const [id, edit] of [...this.edits]) {
      if ((other && edit.layer !== "User") || this.isStand(edit)) this.edits.delete(id);
    }
    if (!first && !other) return;
    for (const spec of this.specs.values()) {
      // A row with a change of the user stays with it.
      const keys = spec.kind === "rules" ? OF_RULES : [spec.key];
      if (!this.editedAny(keys, "User")) this.layers.set(spec.key, this.firstLayer(spec));
    }
  }

  /** The dialog closed: no answer counts any more. */
  end() {
    this.requests.end();
    this.suppressed.end();
  }

  private option(key: string): SettingStateDto | undefined {
    return this.states.get(key);
  }

  /** The value the file of `layer` gives, or gives the entry `entry`; `null` without one that counts. */
  private setAt(key: string, layer: SettingLayer, entry: string | null = null): SettingValueDto | null {
    const option = this.option(key);
    if (entry !== null) return option?.entries.find((at) => at.layer === layer && at.name === entry)?.value ?? null;
    return option?.set.find((at) => at.layer === layer)?.value ?? null;
  }

  /** What is wrong in the file of `layer` with the option, or with its entry `entry`. */
  private wrongAt(key: string, layer: SettingLayer, entry: string | null = null): SettingStateDto["problems"] {
    return this.problems(key).filter((problem) => problem.layer === layer && (entry === null || problem.entry === entry));
  }

  /** What the file of `layer` says of the option or the entry, valid or not, to compare. */
  private stand(key: string, layer: SettingLayer, entry: string | null = null): string {
    return JSON.stringify([this.setAt(key, layer, entry), this.wrongAt(key, layer, entry)]);
  }

  /** Whether the file already says what `edit` would write. */
  private isStand({ key, entry, layer, value, normal, wrong }: Edit): boolean {
    if (wrong !== null) return false;
    if (value?.type === "Targets") {
      const [is, set] = [sidesOf(this.setAt(key, layer, entry)), sidesOf(value)];
      // A side that is wrong may read as it is set and yet hold something else.
      return SIDES.every((side) => set[side] === undefined || (alike(set[side], is[side] ?? []) && !this.wrongAt(key, layer, entry).some((problem) => problem.side === side)));
    }
    if (value !== null) return same(normal ?? value, this.setAt(key, layer, entry));
    return this.setAt(key, layer, entry) === null && this.wrongAt(key, layer, entry).length === 0;
  }

  private edit(key: string, layer: SettingLayer, entry: string | null = null): Edit | undefined {
    return this.edits.get(idOf(key, layer, entry));
  }

  /** Sets the entry `entry` of the option `key` on `layer`; the value `null` removes it. */
  setEntry(key: string, layer: SettingLayer, entry: string | null, value: SettingValueDto | null) {
    const id = idOf(key, layer, entry);
    const began = this.edits.get(id)?.began ?? this.stand(key, layer, entry);
    const edit: Edit = { key, entry, layer, value, typed: null, wrong: null, normal: null, faults: [], began };
    if (this.isStand(edit)) this.edits.delete(id);
    else this.edits.set(id, edit);
  }

  /** The targets the file `name` has on `side`, as the settings file says. */
  private sideStand(name: string, side: TargetSide): string {
    const set = this.setAt(TARGETS, "Project", name);
    return JSON.stringify(sidesOf(set)[side] ?? []);
  }

  /** Sets the targets of the file `name` on `side`. The other side stays as the file has it, unless it is changed too. */
  setTargets(name: string, side: TargetSide, targets: string[]) {
    const before = this.edit(TARGETS, "Project", name);
    // An entry to be removed has no targets on the other side either.
    const removed = before?.value === null;
    const sides: Partial<Targets> = removed ? { Ontology: [], Closure: [] } : sidesOf(before?.value ?? null);
    const now = Object.fromEntries(SIDES.map((of) => [of, this.sideStand(name, of)]));
    const kept = typeof before?.began === "object" ? before.began : {};
    const began = removed ? now : { ...kept, [side]: sides[side] === undefined ? now[side] : kept[side] };
    this.setSides(name, { ...sides, [side]: targets }, removed, began);
  }

  /** Changes the entry of the file `name` to `sides`; one that says what the file says is no change, unless the entry
   *  was `removed` before. */
  private setSides(name: string, sides: Partial<Targets>, removed: boolean, began: Partial<Record<TargetSide, string>>) {
    const edit = (of: Partial<Targets>): Edit => ({ key: TARGETS, entry: name, layer: "Project", value: changeOfSides(of), typed: null, wrong: null, normal: null, faults: [], began });
    const changed = Object.fromEntries(Object.entries(sides).filter(([side, targets]) => removed || !this.isStand(edit({ [side]: targets }))));
    const id = idOf(TARGETS, "Project", name);
    if (this.isStand(edit(changed))) this.edits.delete(id);
    else this.edits.set(id, edit(changed));
  }

  /** The targets of the file `name` with the changes of the dialog. */
  targetsOf(name: string): Targets {
    const own = sidesOf(this.own(TARGETS, "Project", name));
    return { Ontology: own.Ontology ?? [], Closure: own.Closure ?? [] };
  }

  /** Whether the file `name` lies outside the project folder: its targets can only be removed. */
  isOutside(name: string): boolean {
    return this.option(TARGETS)?.entries.some((entry) => entry.name === name && entry.outside) ?? false;
  }

  /** The files with an entry for their targets, be it one that does not count, once the changes are saved. */
  targetFiles(): string[] {
    const option = this.option(TARGETS);
    const pending = [...this.edits.values()].flatMap(({ key, entry }) => (key === TARGETS ? (entry ?? []) : []));
    const found = [...(option?.entries ?? []).map(({ name }) => name), ...this.problems(TARGETS).flatMap(({ entry }) => entry ?? []), ...pending];
    return [...new Set(found)].filter((name) => this.resettable(TARGETS, "Project", name)).sort();
  }

  private put(key: string, layer: EditedLayer, value: SettingValueDto | null, typed: string | null = null, wrong: Message | null = null) {
    const before = this.edit(key, layer);
    // Until the core has looked at the new entries, what it said counts while it may still be about the same rows.
    const faults = before && lengthOf(before.value) === lengthOf(value) ? before.faults : [];
    const edit: Edit = { key, entry: null, layer, value, typed, wrong, normal: null, faults, began: before?.began ?? this.stand(key, layer) };
    // The row stays on the layer changed, whatever layer decides after it.
    this.layers.set(key, layer);
    if (this.isStand(edit)) this.edits.delete(idOf(key, layer));
    else {
      this.edits.set(idOf(key, layer), edit);
      if (value !== null && (lengthOf(value) !== null || value.type === "Text")) void this.check(key, layer, value);
    }
  }

  /** Asks the core how it reads `value` and what does not fit in its entries. A change that says what the file says
   *  stays as it is typed until the files are read again. */
  private async check(key: string, layer: EditedLayer, value: SettingValueDto) {
    let checked: SettingCheckDto;
    try {
      checked = await commands.checkSetting(key, value);
    } catch {
      // The core checks again before it saves.
      return;
    }
    const edit = this.edit(key, layer);
    if (edit && same(edit.value, value)) this.edits.set(idOf(key, layer), { ...edit, normal: checked.value, faults: checked.faults });
  }

  /** The layers of `spec` its row shows: this computer only for an option that belongs nowhere else. What it says of
   *  another one is a note of the row. */
  layersOf(spec: SettingSpecDto): EditedLayer[] {
    const layers = spec.levels.filter(isShared);
    return layers.length === 0 && spec.levels.includes("ProjectLocal") ? ["ProjectLocal"] : layers;
  }

  /** The layer the row of `spec` shows. */
  layerOf(spec: SettingSpecDto): EditedLayer {
    // The options of a rule go with the rules.
    const of = this.isOfRule(spec) ? (this.specs.get(RULES) ?? spec) : spec;
    return this.layers.get(of.key) ?? this.firstLayer(of);
  }

  /** Whether `spec` is an option of a single rule. */
  isOfRule(spec: SettingSpecDto): boolean {
    return spec.kind !== "rules" && spec.kind !== "flags" && OF_RULES.includes(spec.key);
  }

  /** The option `key`. */
  spec(key: string): SettingSpecDto | undefined {
    return this.specs.get(key);
  }

  /** The layer the row of `spec` starts with: the one its value comes from; for the rules, whose entries come from
   *  several, the project if it says something. */
  private firstLayer(spec: SettingSpecDto): EditedLayer {
    const layers = this.layersOf(spec);
    if (spec.kind === "rules") {
      const inProject = OF_RULES.some((key) => [...(this.option(key)?.entries ?? []), ...(this.option(key)?.set ?? [])].some(({ layer }) => layer === "Project"));
      return inProject ? "Project" : "User";
    }
    const origin = this.option(spec.key)?.origin;
    return layers.find((layer) => layer === origin) ?? layers[0] ?? "User";
  }

  chooseLayer(spec: SettingSpecDto, layer: EditedLayer) {
    this.layers.set(spec.key, layer);
  }

  /** Why nothing can be set on `layer`; `null` if it can. */
  locked(layer: SettingLayer): Message | null {
    return this.state?.files.find((file) => file.layer === layer)?.locked ?? null;
  }

  /** The value `layer` gives, or gives the entry `entry`, with the changes of the dialog; `null` without one. */
  own(key: string, layer: SettingLayer, entry: string | null = null): SettingValueDto | null {
    const edit = this.edit(key, layer, entry) ?? this.edit(key, layer);
    if (edit?.value?.type === "Targets") return changeOfSides({ ...sidesOf(this.setAt(key, layer, entry)), ...sidesOf(edit.value) });
    return edit ? edit.value : this.setAt(key, layer, entry);
  }

  /** The value that counts on `layer`: its own, else that of the layers before. */
  valueOn(spec: SettingSpecDto, layer: EditedLayer): SettingValueDto | null {
    return this.own(spec.key, layer) ?? this.below(spec, layer);
  }

  /** The value the layers before `layer` give. */
  private below(spec: SettingSpecDto, layer: EditedLayer): SettingValueDto | null {
    return layer === "Project" && spec.levels.includes("User") && this.ofUser(spec.key) ? this.valueOn(spec, "User") : spec.default;
  }

  /** Whether the value the user has of the option `key` counts in the project. */
  ofUser(key: string): boolean {
    return !OF_RULES.includes(key) || personal(this);
  }

  /** What the field of an option holds: as it was typed, else its value. */
  text(spec: SettingSpecDto, layer: EditedLayer): string {
    if (this.typing?.id === idOf(spec.key, layer)) return this.typing.text;
    const typed = this.edit(spec.key, layer)?.typed;
    if (typed !== null && typed !== undefined) return typed;
    const value = this.valueOn(spec, layer);
    return value?.type === "Int" || value?.type === "Text" ? String(value.value) : "";
  }

  /** The value of the option `key` in effect once the changes are saved. */
  inEffect(key: string): SettingValueDto | null {
    const spec = this.specs.get(key);
    if (!spec) return null;
    return this.valueOn(spec, this.layersOf(spec).at(-1) ?? "User");
  }

  /** Sets the option on `layer`. Back to the value that counts without an entry, a layer without one gets none. */
  set(spec: SettingSpecDto, layer: EditedLayer, value: SettingValueDto) {
    // The core writes no empty table: its entries only add to those of the layers before. What the file holds in it
    // besides texts stays, so that table is not removed.
    const others = this.problems(spec.key).some((problem) => problem.layer === layer && problem.index === null);
    if (value.type === "Map" && value.value.length === 0 && !others) return this.put(spec.key, layer, null);
    const none = this.setAt(spec.key, layer) === null && same(value, this.below(spec, layer));
    this.put(spec.key, layer, none ? null : value);
  }

  /** Takes what is typed into the field of an option. */
  type(spec: SettingSpecDto, layer: EditedLayer, typed: string) {
    const text = typed.trim();
    this.typing = { id: idOf(spec.key, layer), text: typed };
    if (spec.kind === "text") {
      // The core writes no empty text: nothing typed asks for no entry.
      if (text === "") this.put(spec.key, layer, null);
      else this.set(spec, layer, { type: "Text", value: text });
      return;
    }
    const [min, max] = spec.range ?? [Number.MIN_SAFE_INTEGER, Number.MAX_SAFE_INTEGER];
    const number = Number(text);
    const fits = /^-?\d+$/.test(text) && number >= min && number <= max;
    if (fits) this.set(spec, layer, { type: "Int", value: number });
    else this.put(spec.key, layer, null, typed, msg("settings-range", { min: String(min), max: String(max) }));
  }

  /** The field typed into is left: it shows its value again, or what is wrong as it was typed. */
  typed() {
    this.typing = null;
  }

  /** Removes the entry of `layer`: the layers before decide again. */
  reset(spec: SettingSpecDto, layer: EditedLayer) {
    this.typing = null;
    this.put(spec.key, layer, null);
  }

  /** Whether `layer` has an entry of the option to remove, be it one that does not count. */
  resettable(key: string, layer: SettingLayer, entry: string | null = null): boolean {
    const edit = this.edit(key, layer, entry) ?? this.edit(key, layer);
    if (edit) return edit.value !== null || edit.wrong !== null;
    return entry === null ? this.setAt(key, layer) !== null || this.wrongAt(key, layer).length > 0 : this.written(key, layer, entry);
  }

  /** Whether the option is changed on `layer`. */
  edited(key: string, layer: SettingLayer): boolean {
    const edit = this.edit(key, layer);
    return edit !== undefined && !this.isStand(edit);
  }

  /** Whether the entry `entry` of the option `key` is changed on `layer`. */
  editedEntry(key: string, layer: SettingLayer, entry: string): boolean {
    const edit = this.edit(key, layer, entry);
    return edit !== undefined && !this.isStand(edit);
  }

  /** Whether one of the options `keys` or an entry of them is changed on `layer`. */
  editedAny(keys: string[], layer: SettingLayer): boolean {
    return this.pending.some((edit) => edit.layer === layer && keys.includes(edit.key));
  }

  /** Gives up what is changed of the options `keys` on `layer`. */
  discardAny(keys: string[], layer: SettingLayer) {
    for (const [id, edit] of [...this.edits]) if (edit.layer === layer && keys.includes(edit.key)) this.edits.delete(id);
  }

  /** Why what is typed cannot be saved. */
  wrong(key: string, layer: EditedLayer): Message | null {
    const edit = this.edit(key, layer);
    return edit?.wrong ?? edit?.faults.find((fault) => fault.index === null)?.message ?? null;
  }

  /** What does not fit in the entries of a list or table on `layer`, by their places. */
  faults(key: string, layer: EditedLayer): Map<number, Message> {
    const found = this.edit(key, layer)?.faults ?? this.problems(key).filter((problem) => problem.layer === layer);
    return new Map(found.flatMap(({ index, message }) => (index === null ? [] : [[index, message]])));
  }

  /** What is wrong with the option in the files. */
  problems(key: string): SettingStateDto["problems"] {
    return this.option(key)?.problems ?? [];
  }

  /** The problems still there once the changes are saved, without those the entries of `shown` say themselves. */
  problemsLeft(key: string, shown: EditedLayer): SettingStateDto["problems"] {
    return this.problems(key).filter(({ layer, index }) => this.edit(key, layer) === undefined && (index === null || layer !== shown));
  }

  /** The problems of the entry `entry` of a table, or of the table as a whole, still there once the changes are saved.
   *  Setting one side of the targets of a file mends that side alone. */
  problemsOf(key: string, entry: string | null): SettingStateDto["problems"] {
    return this.problems(key).filter((problem) => {
      if (problem.entry !== entry || this.edit(key, problem.layer)) return false;
      const value = this.edit(key, problem.layer, entry)?.value;
      if (value?.type !== "Targets") return value === undefined;
      return problem.side === null || sidesOf(value)[problem.side] === undefined;
    });
  }

  /** The entries of the files for rules and groups that cannot be set, with something of them left to remove. */
  otherEntries(): EntryOf[] {
    const shown = this.ruleGroups;
    const names = { [RULES]: shown.flatMap((group) => group.rules.map((rule) => rule.id)), [GROUPS]: shown.map((group) => group.id) };
    return ([GROUPS, RULES] as const).flatMap((key) => {
      const option = this.option(key);
      const found = [...(option?.entries ?? []).map(({ name }) => name), ...this.problems(key).flatMap(({ entry }) => entry ?? [])];
      return [...new Set(found)]
        .filter((name) => !names[key].includes(name) && LAYERS.some((layer) => this.resettable(key, layer, name)))
        .sort()
        .map((name) => ({ key, name }));
    });
  }

  /** What the option `key` is about. */
  description(key: string): Message {
    return this.specs.get(key)?.description ?? foreign("");
  }

  /** The groups whose rules can be set. */
  get ruleGroups(): RuleGroupDto[] {
    return this.catalog.filter((group) => group.switchable);
  }

  /** The title of the rule `id`; the id itself for one there is not. */
  ruleTitle(id: string): Message {
    return this.catalog.flatMap((group) => group.rules).find((rule) => rule.id === id)?.title ?? foreign(id);
  }

  /** Whether the file of `layer` says something else of the option or the entry than when its change here began. */
  changedElsewhere(key: string, layer: SettingLayer, entry: string | null = null): boolean {
    const edit = this.edit(key, layer, entry);
    if (edit === undefined) return false;
    const { began } = edit;
    if (typeof began === "string") return began !== this.stand(key, layer, entry);
    const set = sidesOf(edit.value);
    return SIDES.some((side) => set[side] !== undefined && began[side] !== this.sideStand(entry ?? "", side));
  }

  /** The value of the files on `layer`, without the changes: the one that counts there. */
  savedOf(spec: SettingSpecDto, layer: EditedLayer): SettingValueDto | null {
    const ofUser = !OF_RULES.includes(spec.key) || (this.setAt(USER_RULES, "ProjectLocal") ?? this.setAt(USER_RULES, "Project"))?.value !== false;
    return this.setAt(spec.key, layer) ?? (layer === "Project" && ofUser && spec.levels.includes("User") ? this.setAt(spec.key, "User") : null) ?? spec.default;
  }

  /** The value the file of `layer` gives an entry; `null` without one. */
  saved(key: string, layer: SettingLayer, entry: string): SettingValueDto | null {
    return this.setAt(key, layer, entry);
  }

  /** Whether the file of `layer` has an entry `entry`, be it one that does not count. */
  written(key: string, layer: SettingLayer, entry: string): boolean {
    return this.setAt(key, layer, entry) !== null || this.wrongAt(key, layer, entry).length > 0;
  }

  /** The value the file of this computer gives the option; `null` without one. */
  savedLocal(key: string): SettingValueDto | null {
    return this.setAt(key, "ProjectLocal");
  }

  /** Gives up the change of the option or the entry on `layer`. */
  discard(key: string, layer: SettingLayer, entry: string | null = null) {
    this.typing = null;
    this.edits.delete(idOf(key, layer, entry));
  }

  /** `message` with the titles of the options it names by their keys. */
  named(message: Message): Message {
    const arg = (of: Arg): Arg => {
      if (of.type === "Message") return { type: "Message", value: this.named(of.value) };
      const title = of.type === "Code" ? this.specs.get(of.value)?.title : undefined;
      return title ? { type: "Message", value: msg("settings-option", { option: title }) } : of;
    };
    return { id: message.id, args: Object.fromEntries(Object.entries(message.args).map(([name, of]) => [name, arg(of)])) };
  }

  /** The option that must be on for `spec` to count, if it is off. */
  private waits(spec: SettingSpecDto): SettingSpecDto | null {
    if (spec.when === null || same(this.inEffect(spec.when), { type: "Bool", value: true })) return null;
    return this.specs.get(spec.when) ?? null;
  }

  /** Why `edit` cannot be saved. */
  private trouble({ wrong, faults, layer }: Edit): Message | null {
    if (wrong !== null || faults.length > 0) return msg("settings-invalid");
    return this.locked(layer) === null ? null : msg("settings-locked");
  }

  /** The changes, without those the files say already and what was typed wrongly into a field that no longer shows. */
  private pending = $derived(
    [...this.edits.values()].filter((edit) => {
      if (this.isStand(edit)) return false;
      const spec = this.specs.get(edit.key);
      return (edit.wrong === null && edit.faults.length === 0) || (spec !== undefined && this.waits(spec) === null);
    }),
  );

  /** Whether something is changed. */
  get changed(): boolean {
    return this.pending.length > 0 || this.suppressed.pending.length > 0;
  }

  /** Why the changes cannot be saved, on `page` or at all. */
  blocked(page: SettingsPageDto | null = null): Message | null {
    for (const edit of this.pending) {
      if (page !== null && !page.sections.some((section) => section.options.includes(edit.key))) continue;
      const why = this.trouble(edit);
      if (why !== null) return why;
    }
    return null;
  }

  /** The titles of the options changed here and elsewhere, on whatever page and layer, that Apply would set. */
  get elsewhere(): Message[] {
    const changed = this.pending.filter((edit) => this.locked(edit.layer) === null && this.changedElsewhere(edit.key, edit.layer, edit.entry));
    // The targets of several files are one option.
    const named = new Map(changed.map((edit) => [idOf(edit.key, "Default", edit.key === TARGETS ? null : edit.entry), edit]));
    return [...named.values()].flatMap(({ key, entry }) => {
      const group = key === GROUPS ? this.catalog.find(({ id }) => id === entry) : undefined;
      return group?.title ?? (key === RULES && entry !== null ? this.ruleTitle(entry) : (this.specs.get(key)?.title ?? []));
    });
  }

  /** Saves the changes; `true` once they are in the files. What could not be saved stays. */
  async apply(): Promise<boolean> {
    if (this.saving || this.blocked() !== null || this.state === null) return false;
    this.unsaved = null;
    if (!this.changed) return true;
    this.saving = true;
    const sent = this.pending;
    const changes = sent.map(({ layer, key, entry, value }) => ({ layer, key, entry, value }));
    const unsuppress = $state.snapshot(this.suppressed.pending);
    try {
      await call(commands.changeSettings(this.state.project, changes, unsuppress));
      this.suppressed.done();
    } catch (err) {
      this.unsaved = messageOf(err);
    }
    void this.load();
    if (unsuppress.length > 0) await this.suppressed.load();
    // A change heard meanwhile is read anew, and only the last reading counts.
    let read: Promise<void>;
    do await (read = this.reading);
    while (read !== this.reading);
    if (this.unsaved === null) {
      for (const { key, layer, entry, value } of sent) {
        const edit = this.edit(key, layer, entry);
        if (edit && edit.wrong === null && same(edit.value, value)) this.edits.delete(idOf(key, layer, entry));
      }
    }
    this.saving = false;
    return this.unsaved === null;
  }

  /** Every page with the options the search finds, in the words shown: by title, description, names of values, the
   *  heading, the page and the key. An option that waits for another one to be on shows to who searches, and while a
   *  change of it is open. */
  hits = $derived.by((): PageHits[] =>
    this.pages.flatMap((page) => {
      const whole = this.finds([page.title, ...(page.group ? [page.group] : [])]);
      const specs = page.sections.flatMap((section) => section.options.flatMap((key) => this.specs.get(key) ?? []));
      const ofRules = specs.some((spec) => spec.kind === "rules");
      const found = (title: Message | null, spec: SettingSpecDto) => whole || this.finds([...(title ? [title] : []), ...wordsOf(spec)]) || hitRange(spec.key, this.query) !== null;
      const rows = page.sections.flatMap((section) =>
        section.options
          .flatMap((key) => this.specs.get(key) ?? [])
          // The groups and the options of single rules show with their rules.
          .filter((spec) => spec.kind !== "flags" && !this.isOfRule(spec))
          .filter((spec) => this.query.trim() !== "" || this.waits(spec) === null || this.pending.some((edit) => edit.key === spec.key))
          .flatMap((spec): Pick<Row, "spec" | "groups">[] => {
            if (spec.kind !== "rules") return found(section.title, spec) ? [{ spec, groups: null }] : [];
            const all = specs.some((of) => (of.kind === "rules" || of.kind === "flags") && found(section.title, of));
            const groups = this.rulesFound(all);
            return groups.length > 0 ? [{ spec, groups }] : [];
          })
          .map(({ spec, groups }, at) => ({ spec, groups, heading: at === 0 ? section.title : null, waits: this.waits(spec) })),
      );
      const suppressed = ofRules && (whole || this.finds([msg("settings-suppressed")]));
      return rows.length > 0 || suppressed ? [{ page, rows, suppressed }] : [];
    }),
  );

  /** The groups with the rules the search finds. */
  private rulesFound(all: boolean): RuleGroupDto[] {
    return matching(this.ruleGroups, (texts) => foundIn(texts, this.query), (key) => this.specs.get(key), all);
  }

  /** How many options and rules the search finds, the suppressions as one. */
  count = $derived(
    this.hits.reduce((sum, { rows, suppressed }) => {
      const found = rows.map(({ groups }) => groups?.reduce((of, { rules }) => of + rules.length, 0) ?? 1);
      return sum + found.reduce((all, of) => all + of, 0) + (suppressed ? 1 : 0);
    }, 0),
  );

  private finds(words: Message[]): boolean {
    return foundIn(words.map((message) => worded(message)), this.query);
  }

  /** The page shown: the one chosen, or the first with hits if it has none. */
  shown = $derived<PageHits | null>(this.hits.find(({ page }) => page.id === this.chosen) ?? this.hits[0] ?? null);
}

/** The words of an option the search looks at. */
function wordsOf(spec: SettingSpecDto): Message[] {
  return [spec.title, spec.description, ...spec.choices.map((choice) => choice.label)];
}

/** Whether `value` is the number of `spec` that has a meaning of its own instead of being an amount. */
export function isNamed(spec: SettingSpecDto, value: SettingValueDto | null): boolean {
  return spec.named !== null && value?.type === spec.named.value.type && value.value === spec.named.value.value;
}

/** `value` of `spec` as words. */
export function valueText(spec: SettingSpecDto, value: SettingValueDto | null): string {
  if (value === null) return "";
  if (value.type === "Bool") return t(value.value ? "settings-on" : "settings-off");
  if (spec.named && isNamed(spec, value)) return worded(spec.named.label);
  if (value.type === "Int") return spec.unit ? t("settings-number", { number: String(value.value), unit: spec.unit }) : String(value.value);
  if (value.type === "Text") {
    const choice = spec.choices.find((c) => c.value === value.value);
    return choice ? worded(choice.label) : value.value === "" ? t("settings-empty") : value.value;
  }
  if (value.type === "Map") {
    const label = (choices: SettingSpecDto["choices"], name: string) => worded(choices.find((choice) => choice.value === name)?.label ?? foreign(name));
    const named: SettingValueDto = { type: "Map", value: value.value.map(([name, of]) => [label(spec.names, name), label(spec.choices, of)]) };
    return entriesText(named) ?? "";
  }
  return value.type === "Targets" ? targetsWords(value) : (entriesText(value) ?? "");
}

/** How many entries a list or table has; `null` for another value. */
function lengthOf(value: SettingValueDto | null): number | null {
  return Array.isArray(value?.value) ? value.value.length : null;
}
