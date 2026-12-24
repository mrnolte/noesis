// The settings dialog without its elements: what the settings files say, what is changed in the dialog and not saved
// yet, and the search. Of the changes only the difference to the files is kept, for each option and layer.

import { type Arg, commands, type Message, type SettingCheckDto, type SettingFaultDto, type SettingLayer, type SettingSpecDto, type SettingsPageDto, type SettingsStateDto, type SettingStateDto, type SettingValueDto } from "../api/bindings";
import { call, messageOf } from "../api/core";
import { Requests } from "../async/requests";
import { SvelteMap } from "svelte/reactivity";
import { msg, t, worded } from "../i18n/i18n.svelte";
import { hitRange } from "../tools/hit";
import { entriesText } from "./entries";

/** The layers the dialog writes. */
export type EditedLayer = Extract<SettingLayer, "User" | "Project">;

/** A change of one option on one layer. */
interface Edit {
  key: string;
  layer: EditedLayer;
  /** The value to set; `null` removes the entry. */
  value: SettingValueDto | null;
  /** What was typed into its field if that is no value (`wrong`). */
  typed: string | null;
  /** Why the value cannot be saved. */
  wrong: Message | null;
  /** A list or table as the files would give it, as the core says; `null` before it answers. */
  normal: SettingValueDto | null;
  /** What does not fit in a list or table, as the core said last. */
  faults: SettingFaultDto[];
  /** What the file said when the change began (`stand`). */
  began: string;
}

/** An option on the page shown. */
export interface Row {
  spec: SettingSpecDto;
  /** The heading of its section where the option is the first of it shown. */
  heading: Message | null;
  /** The option that must be on for this one to count, if it is off. */
  waits: SettingSpecDto | null;
}

/** A page with what the search finds on it. */
export interface PageHits {
  page: SettingsPageDto;
  rows: Row[];
}

const isEdited = (layer: SettingLayer): layer is EditedLayer => layer === "User" || layer === "Project";
const idOf = (key: string, layer: EditedLayer) => `${layer} ${key}`;
const same = (a: SettingValueDto | null, b: SettingValueDto | null) => JSON.stringify(a) === JSON.stringify(b);

export class SettingsDraft {
  /** What the settings files say; `null` until the first answer. */
  state = $state.raw<SettingsStateDto | null>(null);
  private specs = $state.raw(new Map<string, SettingSpecDto>());
  private pages = $state.raw<SettingsPageDto[]>([]);
  private edits = new SvelteMap<string, Edit>();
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
        const [options, pages] = await Promise.all([commands.settingsSchema(), commands.settingsPages()]);
        this.specs = new Map(options.map((spec) => [spec.key, spec]));
        this.pages = pages;
      }
      const state = await call(commands.settingsState());
      if (!ticket.current) return;
      this.unread = null;
      this.take(state);
    } catch (err) {
      if (ticket.current) this.unread = messageOf(err);
    }
  }

  /** Why the settings could not be saved or read. */
  get error(): Message | null {
    const why = this.unsaved ?? this.unread;
    return why && this.named(why);
  }

  private take(state: SettingsStateDto) {
    const other = this.state !== null && this.state.project !== state.project;
    this.state = state;
    if (other) {
      this.typing = null;
      for (const [key, layer] of [...this.layers]) if (layer === "Project") this.layers.delete(key);
    }
    for (const [id, edit] of [...this.edits]) {
      if ((other && edit.layer === "Project") || this.isStand(edit)) this.edits.delete(id);
    }
  }

  /** The dialog closed: no answer counts any more. */
  end() {
    this.requests.end();
  }

  private option(key: string): SettingStateDto | undefined {
    return this.states.get(key);
  }

  /** The value the file of `layer` gives; `null` without one that counts. */
  private setAt(key: string, layer: EditedLayer): SettingValueDto | null {
    return this.option(key)?.set.find((at) => at.layer === layer)?.value ?? null;
  }

  /** What the file of `layer` says of the option, valid or not, to compare. */
  private stand(key: string, layer: EditedLayer): string {
    return JSON.stringify([this.setAt(key, layer), this.problems(key).filter((problem) => problem.layer === layer)]);
  }

  /** Whether the file already says what `edit` would write. */
  private isStand({ key, layer, value, normal, wrong }: Edit): boolean {
    if (wrong !== null) return false;
    if (value !== null) return same(normal ?? value, this.setAt(key, layer));
    return this.setAt(key, layer) === null && !this.problems(key).some((problem) => problem.layer === layer);
  }

  private edit(key: string, layer: EditedLayer): Edit | undefined {
    return this.edits.get(idOf(key, layer));
  }

  private put(key: string, layer: EditedLayer, value: SettingValueDto | null, typed: string | null = null, wrong: Message | null = null) {
    const before = this.edit(key, layer);
    // Until the core has looked at the new entries, what it said counts while it may still be about the same rows.
    const faults = before && lengthOf(before.value) === lengthOf(value) ? before.faults : [];
    const edit: Edit = { key, layer, value, typed, wrong, normal: null, faults, began: before?.began ?? this.stand(key, layer) };
    // The row stays on the layer changed, whatever layer decides after it.
    this.layers.set(key, layer);
    if (this.isStand(edit)) this.edits.delete(idOf(key, layer));
    else {
      this.edits.set(idOf(key, layer), edit);
      if (value !== null && lengthOf(value) !== null) void this.check(key, layer, value);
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

  /** The layers of `spec` the dialog writes. */
  layersOf(spec: SettingSpecDto): EditedLayer[] {
    return spec.levels.filter(isEdited);
  }

  /** The layer the row of `spec` shows: the one chosen, else the one its value comes from. */
  layerOf(spec: SettingSpecDto): EditedLayer {
    const layers = this.layersOf(spec);
    const origin = this.option(spec.key)?.origin;
    return this.layers.get(spec.key) ?? layers.find((layer) => layer === origin) ?? layers[0] ?? "User";
  }

  chooseLayer(spec: SettingSpecDto, layer: EditedLayer) {
    this.layers.set(spec.key, layer);
  }

  /** Why nothing can be set on `layer`; `null` if it can. */
  locked(layer: EditedLayer): Message | null {
    return this.state?.files.find((file) => file.layer === layer)?.locked ?? null;
  }

  /** The value `layer` gives with the changes of the dialog; `null` without one. */
  own(key: string, layer: EditedLayer): SettingValueDto | null {
    const edit = this.edit(key, layer);
    return edit ? edit.value : this.setAt(key, layer);
  }

  /** The value that counts on `layer`: its own, else that of the layers before. */
  valueOn(spec: SettingSpecDto, layer: EditedLayer): SettingValueDto | null {
    return this.own(spec.key, layer) ?? this.below(spec, layer);
  }

  /** The value the layers before `layer` give. */
  private below(spec: SettingSpecDto, layer: EditedLayer): SettingValueDto | null {
    return layer === "Project" && spec.levels.includes("User") ? this.valueOn(spec, "User") : spec.default;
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
  private inEffect(key: string): SettingValueDto | null {
    const spec = this.specs.get(key);
    if (!spec) return null;
    return this.valueOn(spec, this.layersOf(spec).includes("Project") ? "Project" : "User");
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
  resettable(key: string, layer: EditedLayer): boolean {
    const edit = this.edit(key, layer);
    if (edit) return edit.value !== null || edit.wrong !== null;
    return this.setAt(key, layer) !== null || this.problems(key).some((problem) => problem.layer === layer);
  }

  /** Whether the option is changed on `layer`. */
  edited(key: string, layer: EditedLayer): boolean {
    const edit = this.edit(key, layer);
    return edit !== undefined && !this.isStand(edit);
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
    return this.problems(key).filter(({ layer, index }) => (!isEdited(layer) || this.edit(key, layer) === undefined) && (index === null || layer !== shown));
  }

  /** Whether the file of `layer` says something else of the option than when its change here began. */
  changedElsewhere(key: string, layer: EditedLayer): boolean {
    const edit = this.edit(key, layer);
    return edit !== undefined && edit.began !== this.stand(key, layer);
  }

  /** The value of the files on `layer`, without the changes. */
  saved(spec: SettingSpecDto, layer: EditedLayer): SettingValueDto | null {
    return this.setAt(spec.key, layer) ?? (layer === "Project" && spec.levels.includes("User") ? this.setAt(spec.key, "User") : null) ?? spec.default;
  }

  /** Gives up the change of the option on `layer`. */
  discard(key: string, layer: EditedLayer) {
    this.typing = null;
    this.edits.delete(idOf(key, layer));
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
    return this.pending.length > 0;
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
    const keys = new Set(this.pending.filter((edit) => this.locked(edit.layer) === null && this.changedElsewhere(edit.key, edit.layer)).map((edit) => edit.key));
    return [...keys].flatMap((key) => this.specs.get(key)?.title ?? []);
  }

  /** Saves the changes; `true` once they are in the files. What could not be saved stays. */
  async apply(): Promise<boolean> {
    if (this.saving || this.blocked() !== null || this.state === null) return false;
    this.unsaved = null;
    if (!this.changed) return true;
    this.saving = true;
    const sent = this.pending;
    const changes = sent.map(({ layer, key, value }) => ({ layer, key, entry: null, value }));
    try {
      await call(commands.changeSettings(this.state.project, changes, []));
    } catch (err) {
      this.unsaved = messageOf(err);
    }
    void this.load();
    // A change heard meanwhile is read anew, and only the last reading counts.
    let read: Promise<void>;
    do await (read = this.reading);
    while (read !== this.reading);
    if (this.unsaved === null) {
      for (const { key, layer, value } of sent) {
        const edit = this.edit(key, layer);
        if (edit && edit.wrong === null && same(edit.value, value)) this.edits.delete(idOf(key, layer));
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
      const rows = page.sections.flatMap((section) =>
        section.options
          .flatMap((key) => this.specs.get(key) ?? [])
          .filter((spec) => this.query.trim() !== "" || this.waits(spec) === null || this.pending.some((edit) => edit.key === spec.key))
          .filter((spec) => whole || this.finds([...(section.title ? [section.title] : []), ...wordsOf(spec)]) || hitRange(spec.key, this.query) !== null)
          .map((spec, at) => ({ spec, heading: at === 0 ? section.title : null, waits: this.waits(spec) })),
      );
      return rows.length > 0 ? [{ page, rows }] : [];
    }),
  );

  private finds(words: Message[]): boolean {
    return this.query.trim() === "" || words.some((message) => hitRange(worded(message), this.query) !== null);
  }

  /** The page shown: the one chosen, or the first with hits if it has none. */
  shown = $derived<PageHits | null>(this.hits.find(({ page }) => page.id === this.chosen) ?? this.hits[0] ?? null);
}

/** The words of an option the search looks at. */
function wordsOf(spec: SettingSpecDto): Message[] {
  return [spec.title, spec.description, ...spec.choices.map((choice) => choice.label)];
}

/** `value` of `spec` as words. */
export function valueText(spec: SettingSpecDto, value: SettingValueDto | null): string {
  if (value === null) return "";
  if (value.type === "Bool") return t(value.value ? "settings-on" : "settings-off");
  if (value.type === "Int") return spec.unit ? t("settings-number", { number: String(value.value), unit: spec.unit }) : String(value.value);
  if (value.type === "Text") {
    const choice = spec.choices.find((c) => c.value === value.value);
    return choice ? worded(choice.label) : value.value === "" ? t("settings-empty") : value.value;
  }
  return entriesText(value) ?? "";
}

/** How many entries a list or table has; `null` for another value. */
function lengthOf(value: SettingValueDto | null): number | null {
  return Array.isArray(value?.value) ? value.value.length : null;
}
