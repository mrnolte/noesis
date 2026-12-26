// Options that only a project has, in the settings dialog: its lists of files, the language targets of its ontologies
// and what new entities get, some of it on this computer alone.

import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { flushSync } from "svelte";
import { afterEach, expect, it } from "vitest";
import type { SettingChangeDto, SettingLayer, SettingsStateDto, SettingValueDto, TargetSide } from "../api/bindings";
import { foreign } from "../i18n/i18n.svelte";
import { uiSettings } from "../settings.svelte";
import { Workspace } from "../shell/workspace.svelte";
import * as core from "../../test/settings";
import { cleanUp, emitCore, mountTest, uiSettingsOf, until } from "../../test/helpers";
import SettingsDialog from "./SettingsDialog.svelte";

const TARGETS = "language.target";
const LOCKED = "project.locked";
const EXCLUDE = "project.exclude";

let ws: Workspace | null = null;
let closed = 0;
afterEach(() =>
  cleanUp({
    afterUnmount: () => {
      ws?.stop();
      ws = null;
      closed = 0;
    },
  }),
);

const list = (...value: string[]): SettingValueDto => ({ type: "List", value });
const sides = (ontology: string[] | null, closure: string[] | null): SettingValueDto => ({ type: "Targets", value: { ontology, closure } });

interface Wrong {
  layer: SettingLayer;
  key: string;
  entry: string | null;
  side: TargetSide | null;
}

/** The settings files of a project. */
class Files {
  targets: Record<string, [ontology: string[], closure: string[]]> = {};
  lists: { layer: SettingLayer; key: string; value: SettingValueDto }[] = [];
  problems: Wrong[] = [];
  /** The entries of lists that name a file. */
  there: string[] = [];
  sent: SettingChangeDto[] = [];
  /** A text that does not fit. */
  unfit: string | null = null;

  state(): SettingsStateDto {
    const file = (layer: SettingLayer) => ({ layer, path: "/s.toml", locked: null });
    return {
      project: "/p",
      files: [file("User"), file("Project"), file("ProjectLocal")],
      options: core.SCHEMA.map(({ key, default: value }) => {
        const set = this.lists.filter((of) => of.key === key).map(({ layer, value }) => ({ layer, value }));
        return {
          key,
          value: set.at(-1)?.value ?? value,
          origin: set.at(-1)?.layer ?? "Default",
          set,
          entries: key === TARGETS ? Object.entries(this.targets).map(([name, [ontology, closure]]) => ({ layer: "Project", name, value: sides(ontology, closure), outside: name.startsWith("/") })) : [],
          problems: this.problems.filter((of) => of.key === key).map(({ layer, entry, side }) => ({ layer, index: null, entry, side, message: foreign(`${side ?? "all"} does not fit`) })),
        };
      }),
    };
  }

  change({ layer, key, entry, value }: SettingChangeDto) {
    if (key !== TARGETS || entry === null) {
      this.lists = this.lists.filter((of) => of.key !== key || of.layer !== layer);
      this.problems = this.problems.filter((of) => of.key !== key || of.layer !== layer);
      if (value !== null) this.lists.push({ layer, key, value });
      return;
    }
    const set = value?.type === "Targets" ? value.value : { ontology: [], closure: [] };
    const [ontology, closure] = this.targets[entry] ?? [[], []];
    this.targets[entry] = [set.ontology ?? ontology, set.closure ?? closure];
    if (this.targets[entry].every((side) => side.length === 0)) delete this.targets[entry];
    const mended = (side: TargetSide | null) => value === null || (side === "Ontology" && set.ontology !== null) || (side === "Closure" && set.closure !== null);
    this.problems = this.problems.filter((of) => of.entry !== entry || !mended(of.side));
  }
}

/** The dialog open on the page `page` over the project of `files`. */
async function opened(files = new Files(), page = "project") {
  mockIPC(
    (cmd, args) => {
      if (cmd === "settings_schema") return core.SCHEMA;
      if (cmd === "settings_pages") return core.PAGES;
      if (cmd === "rule_catalog") return core.CATALOG;
      if (cmd === "suppressions") return [];
      if (cmd === "settings_state") return structuredClone(files.state());
      if (cmd === "check_setting") {
        const { value } = args as { value: SettingValueDto };
        return value.value === files.unfit ? { value: null, faults: [{ index: null, message: foreign("no such thing") }] } : { value, faults: [] };
      }
      if (cmd === "entries_with_file") return (args as { entries: string[] }).entries.map((entry) => files.there.includes(entry));
      if (cmd === "read_language_target") return (args as { text: string }).text.toUpperCase();
      if (cmd === "change_settings") {
        const { changes } = structuredClone(args) as unknown as { changes: SettingChangeDto[] };
        files.sent.push(...changes);
        for (const change of changes) files.change(change);
      }
      return null;
    },
    { shouldMockEvents: true },
  );
  mockWindows("main");
  uiSettings.current ??= uiSettingsOf();
  ws = new Workspace();
  const doc = (key: string, origin: "Project" | "External") => ({ id: 0, path: { path: key, shown: key }, key, origin: { type: origin }, name: "", format: "Turtle", keeps_text: true });
  ws.project = { revision: 1, root: "/p", documents: [doc("sub/b.ttl", "Project"), doc("a.ttl", "Project"), doc("/x/far.ttl", "External")], current: null, name: "p", has_settings: true } as unknown as Workspace["project"];
  ws.settingsPage = page;
  await ws.listen();
  mountTest(SettingsDialog, { target: document.body, props: { ws, onclose: () => closed++ } });
  await until(() => document.querySelector("[data-key]") !== null);
  return files;
}

const words = (element: Element | null | undefined) => (element?.textContent ?? "").replace(/\s+/g, " ").trim();
const option = (key: string) => document.querySelector<HTMLElement>(`[data-key="${key}"]`)!;
const row = (file: string) => option(TARGETS).querySelector<HTMLElement>(`[data-entry="${file}"]`);
const cells = (file: string) => [...row(file)!.querySelectorAll<HTMLButtonElement>("td .pill")];
const shown = (file: string) => cells(file).map(words);
const popup = () => document.querySelector<HTMLElement>(".tpop");

function button(name: string, within: ParentNode = document): HTMLButtonElement {
  const found = [...within.querySelectorAll("button")].find((b) => words(b) === name);
  if (!found) throw new Error(`no button ${name}`);
  return found;
}
function press(name: string, within: ParentNode = document) {
  button(name, within).focus();
  button(name, within).click();
  flushSync();
}
/** Turns the profiles `titles` on or off for a side of `file`. */
async function choose(file: string, side: 0 | 1, ...titles: string[]) {
  cells(file)[side].focus();
  cells(file)[side].click();
  await until(() => popup() !== null);
  for (const title of titles) {
    [...popup()!.querySelectorAll<HTMLElement>("[role=checkbox]")].find((item) => words(item).endsWith(title))!.click();
    flushSync();
  }
  press("OK", popup()!);
  await until(() => popup() === null);
}
async function apply(files: Files) {
  press("Apply");
  await until(() => files.sent.length > 0 && button("Apply").disabled && !button("Cancel").disabled);
}

it("chosen_targets_wait_for_apply_and_send_the_side_changed", async () => {
  const files = new Files();
  files.targets = { "a.ttl": [["EL"], ["DL"]] };
  await opened(files);
  expect([...option(TARGETS).querySelectorAll<HTMLElement>("[data-entry]")].map((e) => e.dataset.entry)).toEqual(["a.ttl", "sub/b.ttl"]);
  expect([shown("a.ttl"), shown("sub/b.ttl")]).toEqual([["EL", "DL"], ["none", "none"]]);
  await choose("a.ttl", 0, "OWL 2 EL", "OWL 2 QL");
  await choose("sub/b.ttl", 1, "OWL 2 RL");
  expect([shown("a.ttl"), shown("sub/b.ttl")]).toEqual([["QL", "DL"], ["none", "RL"]]);
  expect(files.sent).toEqual([]);
  await apply(files);
  expect(files.sent).toEqual([
    { layer: "Project", key: TARGETS, entry: "a.ttl", value: sides(["QL"], null) },
    { layer: "Project", key: TARGETS, entry: "sub/b.ttl", value: sides(null, ["RL"]) },
  ]);
  expect(shown("a.ttl")).toEqual(["QL", "DL"]);
});

it("targets_set_back_are_no_change", async () => {
  const files = new Files();
  files.targets = { "a.ttl": [["EL", "QL"], []] };
  await opened(files);
  await choose("a.ttl", 0, "OWL 2 EL");
  await choose("a.ttl", 1, "OWL 2 DL");
  expect(button("Apply").disabled).toBe(false);
  await choose("a.ttl", 1, "OWL 2 DL");
  await choose("a.ttl", 0, "OWL 2 EL");
  expect(button("Apply").disabled).toBe(true);
});

it("escape_closes_the_choice_of_targets_alone", async () => {
  await opened();
  const cell = cells("a.ttl")[1];
  cell.focus();
  cell.click();
  await until(() => popup()?.contains(document.activeElement) ?? false);
  const escape = () => document.activeElement!.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
  escape();
  await until(() => popup() === null);
  expect(closed).toBe(0);
  await until(() => document.activeElement === cell);
  escape();
  expect(closed).toBe(1);
});

it("a_side_that_is_wrong_shows_until_it_is_set", async () => {
  const files = new Files();
  files.targets = { "a.ttl": [["EL"], ["ALX"]] };
  files.problems = [{ layer: "Project", key: TARGETS, entry: "a.ttl", side: "Closure" }];
  await opened(files);
  const why = "In the project: Closure does not fit";
  expect(words(row("a.ttl"))).toContain(why);
  // The other side does not mend it, neither before nor after it is saved.
  await choose("a.ttl", 0, "OWL 2 QL");
  expect(words(row("a.ttl"))).toContain(why);
  await apply(files);
  expect(files.sent[0].value).toEqual(sides(["EL", "QL"], null));
  expect(words(row("a.ttl"))).toContain(why);
  cells("a.ttl")[1].click();
  await until(() => popup() !== null);
  const name = popup()!.querySelector("input")!;
  name.value = "";
  name.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
  await until(() => !button("OK", popup()!).disabled);
  press("OK", popup()!);
  await until(() => popup() === null);
  expect(words(row("a.ttl"))).not.toContain("does not fit");
  files.sent = [];
  await apply(files);
  expect(files.sent[0].value).toEqual(sides(null, []));
});

it("targets_that_do_not_fit_can_be_removed", async () => {
  const files = new Files();
  files.targets = { "gone.ttl": [["EL"], []], "a.ttl": [["ALX"], ["DL"]], "/x/far.ttl": [["QL"], []] };
  files.problems = [
    { layer: "Project", key: TARGETS, entry: "gone.ttl", side: null },
    { layer: "Project", key: TARGETS, entry: "a.ttl", side: "Ontology" },
  ];
  await opened(files);
  expect(row("gone.ttl")!.querySelector(".pill")).toBeNull();
  expect(words(row("gone.ttl"))).toContain("Ontology: EL; Imports Closure: none");
  press("Remove", row("gone.ttl")!);
  expect(row("gone.ttl")).toBeNull();
  // The side that fits stays.
  expect(() => button("Remove", row("a.ttl")!)).toThrow();
  press("Reset", row("a.ttl")!);
  expect([shown("a.ttl"), words(row("a.ttl")).includes("does not fit")]).toEqual([["none", "DL"], false]);
  await until(() => document.activeElement === cells("a.ttl")[0]);
  await apply(files);
  expect(files.sent.map(({ entry, value }) => [entry, value])).toEqual([
    ["gone.ttl", null],
    ["a.ttl", sides([], null)],
  ]);
});

it("targets_outside_the_project_can_only_be_removed", async () => {
  const files = new Files();
  files.targets = { "/x/far.ttl": [["QL"], []] };
  files.problems = [{ layer: "Project", key: TARGETS, entry: "/x/far.ttl", side: "Closure" }];
  await opened(files);
  expect(shown("/x/far.ttl")).toEqual(["QL", "none"]);
  expect(cells("/x/far.ttl").map((cell) => cell.disabled)).toEqual([true, true]);
  expect(words(row("/x/far.ttl"))).toContain("Outside the project folder: these targets can only be removed.");
  expect(() => button("Reset", row("/x/far.ttl")!)).toThrow();
  press("Remove", row("/x/far.ttl")!);
  expect(row("/x/far.ttl")).toBeNull();
  await apply(files);
  expect(files.sent).toEqual([{ layer: "Project", key: TARGETS, entry: "/x/far.ttl", value: null }]);
});

it("each_wrong_side_is_reset_by_itself", async () => {
  const files = new Files();
  files.targets = { "a.ttl": [[], ["DL"]] };
  files.problems = (["Ontology", "Closure"] as const).map((side) => ({ layer: "Project", key: TARGETS, entry: "a.ttl", side }));
  await opened(files);
  const resets = () => [...row("a.ttl")!.querySelectorAll<HTMLButtonElement>("button.act")];
  expect(resets().map((of) => of.getAttribute("aria-label"))).toEqual(["Reset Ontology for a.ttl", "Reset Imports Closure for a.ttl"]);
  resets()[0].click();
  flushSync();
  expect(words(row("a.ttl"))).toContain("Closure does not fit");
  expect(words(row("a.ttl"))).not.toContain("Ontology does not fit");
  expect(shown("a.ttl")).toEqual(["none", "DL"]);
});

it("an_entry_that_is_wrong_as_a_whole_is_removed", async () => {
  const files = new Files();
  files.targets = { "a.ttl": [["EL"], []] };
  files.problems = [{ layer: "Project", key: TARGETS, entry: "a.ttl", side: null }];
  await opened(files);
  press("Remove", row("a.ttl")!);
  await apply(files);
  expect(files.sent.map(({ entry, value }) => [entry, value])).toEqual([["a.ttl", null]]);
});

it("the_focus_goes_to_the_next_entry_once_one_is_removed", async () => {
  const files = new Files();
  files.targets = { "gone1.ttl": [["EL"], []], "gone2.ttl": [["EL"], []], "gone3.ttl": [["EL"], []] };
  files.problems = Object.keys(files.targets).map((entry) => ({ layer: "Project", key: TARGETS, entry, side: null }));
  await opened(files);
  press("Remove", row("gone2.ttl")!);
  await until(() => document.activeElement === button("Remove", row("gone3.ttl")!));
  press("Remove", row("gone3.ttl")!);
  await until(() => document.activeElement === button("Remove", row("gone1.ttl")!));
  press("Remove", row("gone1.ttl")!);
  await until(() => document.activeElement === cells("sub/b.ttl")[0]);
});

it("targets_changed_elsewhere_say_so_for_the_side_changed_here", async () => {
  const files = await opened();
  const elsewhere = async (ontology: string[], closure: string[]) => {
    files.targets = { "a.ttl": [ontology, closure] };
    await emitCore("SettingsChanged", { keys: [TARGETS], layers: [TARGETS] });
  };
  await choose("a.ttl", 0, "OWL 2 EL");
  await elsewhere([], ["DL"]);
  await until(() => shown("a.ttl").join() === "EL,DL");
  expect(words(row("a.ttl"))).not.toContain("Changed elsewhere");
  // Changed only now, the other side is compared with what it was then.
  await choose("a.ttl", 1, "OWL 2 QL");
  expect(words(row("a.ttl"))).not.toContain("Changed elsewhere");
  await elsewhere(["RL"], ["DL"]);
  await until(() => words(row("a.ttl")).includes("Changed elsewhere: Ontology: RL; Imports Closure: DL"));
  expect(words(document.querySelector(".elsewhere"))).toContain("Language Targets");
  press("Use That Value", row("a.ttl")!);
  expect(shown("a.ttl")).toEqual(["RL", "DL"]);
  expect(button("Apply").disabled).toBe(true);
});

it("a_path_without_a_file_says_so_and_is_saved_all_the_same", async () => {
  const files = new Files();
  files.lists = [{ layer: "Project", key: EXCLUDE, value: list("old.ttl", "a.ttl") }];
  files.there = ["a.ttl"];
  await opened(files);
  const items = () => [...option(EXCLUDE).querySelectorAll<HTMLElement>("li")];
  await until(() => words(items()[0]).includes("No such file in the project"));
  expect(words(items()[1])).toBe("");
  const field = items()[0].querySelector("input")!;
  const named = field.getAttribute("aria-describedby")!.split(" ").map((id) => words(document.getElementById(id)));
  expect(named[0]).toBe("No such file in the project");
  expect(field.getAttribute("aria-invalid")).toBe("false");
  field.value = "older.ttl";
  field.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
  await until(() => words(items()[0]).includes("No such file"));
  await apply(files);
  expect(files.sent[0].value).toEqual(list("older.ttl", "a.ttl"));
});

it("a_file_that_comes_or_goes_is_noticed_at_once", async () => {
  const files = new Files();
  files.lists = [{ layer: "Project", key: EXCLUDE, value: list("old.ttl") }];
  await opened(files);
  const item = () => words(option(EXCLUDE).querySelector("li"));
  await until(() => item().includes("No such file"));
  files.there = ["old.ttl"];
  files.targets = { "gone.ttl": [["EL"], []] };
  files.problems = [{ layer: "Project", key: TARGETS, entry: "gone.ttl", side: null }];
  await emitCore("FilesChanged", { folders: [""], removed: [] });
  await until(() => !item().includes("No such file") && row("gone.ttl") !== null);
  // Also with the list changed and not saved.
  const field = option(EXCLUDE).querySelector<HTMLInputElement>("li input")!;
  field.value = "new.ttl";
  field.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
  await until(() => item().includes("No such file"));
  files.there = ["new.ttl"];
  await emitCore("FilesChanged", { folders: [""], removed: [] });
  await until(() => !item().includes("No such file"));
});

it("files_locked_on_this_computer_alone_show_and_can_be_reset", async () => {
  const files = new Files();
  files.lists = [
    { layer: "Project", key: LOCKED, value: list("vendor") },
    { layer: "ProjectLocal", key: LOCKED, value: list("a.ttl", "sub") },
  ];
  await opened(files);
  expect(option(LOCKED).querySelector<HTMLInputElement>("li input")!.value).toBe("vendor");
  const note = () => [...option(LOCKED).querySelectorAll<HTMLElement>(".note")].find((of) => words(of).includes("a.ttl, sub"))!;
  expect(words(note())).toContain("Only on this computer: a.ttl, sub");
  press("Reset", note());
  expect(words(note())).toContain("Goes with Apply: the value on this computer (a.ttl, sub)");
  press("Keep", note());
  expect(button("Apply").disabled).toBe(true);
  press("Reset", note());
  await apply(files);
  expect(files.sent).toEqual([{ layer: "ProjectLocal", key: LOCKED, entry: null, value: null }]);
});

it("a_wrong_value_of_this_computer_can_be_reset", async () => {
  const files = new Files();
  files.problems = [{ layer: "ProjectLocal", key: "diagnostics.exclude", entry: null, side: null }];
  await opened(files, "inspections");
  expect(words(option("diagnostics.exclude"))).toContain("On this computer: all does not fit");
  press("Reset", option("diagnostics.exclude"));
  expect(words(option("diagnostics.exclude"))).toContain("Goes with Apply");
  await apply(files);
  expect(files.sent).toEqual([{ layer: "ProjectLocal", key: "diagnostics.exclude", entry: null, value: null }]);
});

const AUTO = "new_entities.auto_id";
const FIRST = "new_entities.first_id";
const RANGE = "new_entities.id_range";
const CASES = "new_entities.name_case";
const GOES_TO = "new_entities.targets";
const textOf = (value: string): SettingValueDto => ({ type: "Text", value });
const numbered = (): Files["lists"] => [{ layer: "Project", key: AUTO, value: { type: "Bool", value: true } }];

function write(field: HTMLInputElement, value: string) {
  field.value = value;
  field.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
}
function select(field: HTMLSelectElement, value: string) {
  field.value = value;
  field.dispatchEvent(new Event("change", { bubbles: true }));
  flushSync();
}

it("an_option_of_this_computer_is_changed_on_its_own_layer", async () => {
  const files = new Files();
  files.lists = [...numbered(), { layer: "ProjectLocal", key: RANGE, value: textOf("1-9") }];
  await opened(files, "new-entities");
  const field = option(RANGE).querySelector("input")!;
  expect(field.value).toBe("1-9");
  expect(words(option(RANGE).querySelector(".only"))).toBe("Only on This Computer");
  // The row itself is about this computer: no note repeats it.
  expect(words(option(RANGE))).not.toContain("Only on this computer:");
  write(field, "2000-2999");
  await apply(files);
  expect(files.sent).toEqual([{ layer: "ProjectLocal", key: RANGE, entry: null, value: textOf("2000-2999") }]);
  expect(words(option(RANGE))).toContain("Set on this computer");
  files.sent = [];
  press("Reset", option(RANGE));
  await apply(files);
  expect(files.sent).toEqual([{ layer: "ProjectLocal", key: RANGE, entry: null, value: null }]);
  expect(option(RANGE).querySelector("input")!.value).toBe("");
});

it("options_of_the_project_offer_no_local_layer", async () => {
  const files = new Files();
  files.lists = numbered();
  await opened(files, "new-entities");
  expect(option(FIRST).querySelector(".layers")).toBeNull();
  expect(words(option(FIRST).querySelector(".only"))).toBe("Project");
  write(option(FIRST).querySelector("input")!, "MFG_0001");
  await apply(files);
  expect(files.sent).toEqual([{ layer: "Project", key: FIRST, entry: null, value: textOf("MFG_0001") }]);
});

it("a_value_in_a_file_where_it_does_not_belong_can_be_removed_there", async () => {
  const files = new Files();
  files.lists = numbered();
  files.problems = [{ layer: "Project", key: RANGE, entry: null, side: null }];
  await opened(files, "new-entities");
  expect(words(option(RANGE))).toContain("In the project: all does not fit");
  press("Reset", option(RANGE));
  expect(words(option(RANGE))).not.toContain("does not fit");
  expect(words(option(RANGE))).toContain("Goes with Apply");
  press("Keep", option(RANGE));
  expect(button("Apply").disabled).toBe(true);
  press("Reset", option(RANGE));
  await apply(files);
  expect(files.sent).toEqual([{ layer: "Project", key: RANGE, entry: null, value: null }]);
});

it("what_is_typed_into_a_text_is_checked_at_once", async () => {
  const files = new Files();
  files.lists = numbered();
  files.unfit = "MFG_";
  await opened(files, "new-entities");
  write(option(FIRST).querySelector("input")!, "MFG_");
  await until(() => words(option(FIRST)).includes("no such thing"));
  expect(button("Apply").disabled).toBe(true);
  write(option(FIRST).querySelector("input")!, "MFG_1");
  await until(() => !button("Apply").disabled);
  expect(words(option(FIRST))).not.toContain("no such thing");
});

it("kinds_are_chosen_from_a_list", async () => {
  const files = new Files();
  await opened(files, "new-entities");
  const fields = (key: string) => [...option(key).querySelectorAll<HTMLSelectElement>("li select")];
  press("Add", option(CASES));
  const [kind, letter] = fields(CASES);
  expect([...kind.options].map(words)).toEqual(["Kind", "Class", "Object Property", "Data Property", "Annotation Property", "Individual", "Datatype"]);
  expect([...letter.options].map(words)).toEqual(["First Letter", "Uppercase", "Lowercase", "As Typed"]);
  select(kind, "individual");
  select(fields(CASES)[1], "upper");
  press("Add", option(GOES_TO));
  select(fields(GOES_TO)[0], "class");
  const target = option(GOES_TO).querySelector<HTMLInputElement>("li input")!;
  expect([...target.list!.options].map((of) => of.value)).toEqual(["a.ttl", "b.ttl"]);
  write(target, "b.ttl");
  await apply(files);
  expect(files.sent).toEqual([
    { layer: "Project", key: CASES, entry: null, value: { type: "Map", value: [["individual", "upper"]] } },
    { layer: "Project", key: GOES_TO, entry: null, value: { type: "Map", value: [["class", "b.ttl"]] } },
  ]);
});

it("the_number_fields_show_once_numbering_is_on", async () => {
  await opened(new Files(), "new-entities");
  const shown = () => [FIRST, "new_entities.first_ids", RANGE].map((key) => option(key) !== null);
  expect(shown()).toEqual([false, false, false]);
  option(AUTO).querySelector("input")!.click();
  flushSync();
  expect(shown()).toEqual([true, true, true]);
});
