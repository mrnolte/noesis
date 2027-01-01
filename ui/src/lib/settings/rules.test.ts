// Rules, groups and suppressions in the settings dialog, with the options, pages and rules of the core.

import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { flushSync } from "svelte";
import { afterEach, expect, it } from "vitest";
import type { SettingChangeDto, SettingEntryDto, SettingLayer, SettingsStateDto, SettingValueDto, SuppressionDto } from "../api/bindings";
import { app } from "../actions/platform.svelte";
import { foreign, msg } from "../i18n/i18n.svelte";
import { icons } from "../icons";
import { SEVERITY_ICON } from "../problems/severity";
import { uiSettings } from "../settings.svelte";
import { Workspace } from "../shell/workspace.svelte";
import * as core from "../../test/settings";
import { cleanUp, emitCore, mountTest, pressAt as dispatchKey, uiSettingsOf, until } from "../../test/helpers";
import SettingsDialog from "./SettingsDialog.svelte";

const RULES = "diagnostics.rules";
const GROUPS = "diagnostics.groups";
const UNUSED = "prefix.unused";
const ALL = { revision: 1, added: [], removed: [], changed: [], all: true };

/** Presses a key at `element`, with what follows from it shown. */
const pressAt = (element: Element, init: KeyboardEventInit) => {
  dispatchKey(element, init);
  flushSync();
};

// The DOM of the tests has no layout, so nothing to scroll.
Element.prototype.scrollIntoView ??= () => {};

let ws: Workspace | null = null;
afterEach(() =>
  cleanUp({
    afterUnmount: () => {
      ws?.stop();
      ws = null;
    },
  }),
);

const bool = (value: boolean): SettingValueDto => ({ type: "Bool", value });
const text = (value: string): SettingValueDto => ({ type: "Text", value });

type Entry = SettingEntryDto & { key: string };
const at = (layer: SettingLayer, key: string, name: string, value: SettingValueDto): Entry => ({ layer, key, name, value, outside: false });
const suppressed = (rule: string, file: string, more: Partial<SuppressionDto> = {}): SuppressionDto => ({ index: 0, rule, file, at: null, place: foreign("Whole file"), stale: null, ...more });

/** What the files of the user and the project say of rules. */
class Files {
  project: string | null = "/p";
  entries: Entry[] = [];
  problems: { layer: SettingLayer; key: string; entry: string | null }[] = [];
  /** The values of options as a whole. */
  sets: { layer: SettingLayer; key: string; value: SettingValueDto }[] = [];
  userRules = true;
  /** The layers whose files cannot be changed. */
  locked: SettingLayer[] = [];
  suppressions: SuppressionDto[] = [];
  /** Whether the suppressions cannot be read. */
  unreadable = false;
  sent: { changes: SettingChangeDto[]; unsuppress: SuppressionDto[] }[] = [];

  state(): SettingsStateDto {
    const file = (layer: SettingLayer) => ({ layer, path: "/s.toml", locked: this.locked.includes(layer) ? foreign("broken") : null });
    return {
      project: this.project,
      files: [file("User"), file("Project"), file("ProjectLocal")],
      options: core.SCHEMA.map(({ key, default: value }) => {
        const personal = key === "diagnostics.user_rules" && !this.userRules ? bool(false) : null;
        return {
          key,
          value: personal ?? value,
          origin: personal ? "Project" : "Default",
          set: personal ? [{ layer: "Project", value: personal }] : this.sets.filter((of) => of.key === key).map(({ layer, value }) => ({ layer, value })),
          entries: this.entries.filter((entry) => entry.key === key).map(({ layer, name, value, outside }) => ({ layer, name, value, outside })),
          problems: this.problems.filter((p) => p.key === key).map(({ layer, entry }) => ({ layer, index: null, entry, side: null, message: foreign("does not fit") })),
        };
      }),
    };
  }

  change(changes: SettingChangeDto[], unsuppress: SuppressionDto[]) {
    for (const { layer, key, entry, value } of changes) {
      const others = (of: { layer: SettingLayer; key: string }, name: string | null) => of.layer !== layer || of.key !== key || (entry !== null && name !== entry);
      this.entries = this.entries.filter((of) => others(of, of.name));
      this.problems = this.problems.filter((of) => others(of, of.entry));
      if (key === "diagnostics.user_rules") this.userRules = value?.value !== false;
      else if (value !== null && entry !== null) this.entries.push(at(layer, key, entry, value));
    }
    // One entry for each given, as the core does it: others alike stay.
    for (const gone of unsuppress) {
      const at = this.suppressions.findIndex((of) => gone.rule === of.rule && gone.file === of.file);
      if (at >= 0) this.suppressions = this.suppressions.toSpliced(at, 1);
    }
  }
}

function speak(language: "English" | "German") {
  uiSettings.current = uiSettingsOf({ language });
  flushSync();
}

/** How often the dialog asked to close. */
let closed = 0;

/** The dialog open on the page of the rules. */
async function opened(files = new Files(), prepare: (ws: Workspace) => void = (w) => (w.settingsPage = "inspections")) {
  mockIPC(
    (cmd, args) => {
      if (cmd === "settings_schema") return core.SCHEMA;
      if (cmd === "settings_pages") return core.PAGES;
      if (cmd === "rule_catalog") return core.CATALOG;
      if (cmd === "settings_state") return structuredClone(files.state());
      if (cmd === "suppressions") return files.unreadable ? Promise.reject(new Error("not read")) : structuredClone(files.suppressions);
      if (cmd === "change_settings") {
        const sent = structuredClone(args) as unknown as (typeof files.sent)[number];
        files.sent.push({ changes: sent.changes, unsuppress: sent.unsuppress });
        files.change(sent.changes, sent.unsuppress);
      }
      return null;
    },
    { shouldMockEvents: true },
  );
  closed = 0;
  mockWindows("main");
  uiSettings.current ??= uiSettingsOf();
  const w = new Workspace();
  ws = w;
  w.project = { revision: 1, root: "/p", documents: [], current: null, name: "p", has_settings: true };
  prepare(w);
  await w.listen();
  mountTest(SettingsDialog, { target: document.body, props: { ws: w, onclose: () => closed++ } });
  await until(() => item(UNUSED) !== null && !document.querySelector("[inert]"));
  return { files, ws: w };
}

const words = (element: Element | null) => (element?.textContent ?? "").replace(/\s+/g, " ").trim();
/** The row of a rule or a group in the tree. */
const item = (name: string) => document.querySelector<HTMLElement>(`[role="treeitem"]:is([data-key="rule:${name}"], [data-key="group:${name}"])`);
/** What the dialog says of a rule or a group, chosen in the tree, or of an entry of the files that names neither. */
function row(name: string): HTMLElement | null {
  if (item(name)?.getAttribute("aria-selected") === "false") click(item(name)!.querySelector<HTMLElement>(".name")!);
  return document.querySelector<HTMLElement>(`[data-entry="${name}"]`);
}
/** The field of the severity of a rule. */
const select = (rule: string) => row(rule)!.querySelector<HTMLButtonElement>("[role=combobox]")!;
/** The words of what a rule is set to. */
const shown = (rule: string) => words(select(rule));
const box = (name: string) => item(name)!.querySelector<HTMLInputElement>("input")!;
/** The rules in the tree. */
const listed = () => [...document.querySelectorAll<HTMLElement>('[role="treeitem"][data-key^="rule:"]')].map((e) => e.dataset.key!.slice(5));
/** Presses the filter for the severity `name`. */
const severity = (name: string) => click(document.querySelector<HTMLElement>(`.rules .filter button[aria-label="${name}"]`)!);
/** The one row of the tree that is chosen. */
const chosen = () => [...document.querySelectorAll<HTMLElement>('[role="treeitem"][aria-selected="true"]')].map((e) => e.dataset.key).join(" ");
const tree = () => document.querySelector<HTMLElement>('[role="tree"]')!;
function filter(text: string) {
  const field = document.querySelector<HTMLInputElement>(".rules .filter input")!;
  field.value = text;
  field.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
}
const said = (name: string) => words(row(name));

/** The entry of the open list of severities for `value`. */
const severityOption = (value: string) => document.querySelector<HTMLElement>(`[role="option"][data-value="${value}"]`)!;
function choose(rule: string, value: string) {
  click(select(rule));
  click(severityOption(value));
}
function button(name: string, within: ParentNode = document): HTMLButtonElement {
  const found = [...within.querySelectorAll("button")].find((b) => words(b) === name);
  if (!found) throw new Error(`no button ${name}`);
  return found;
}
function press(name: string, within: ParentNode = document) {
  button(name, within).click();
  flushSync();
}
const click = (element: HTMLElement) => {
  element.click();
  flushSync();
};
async function apply(files: Files) {
  const count = files.sent.length + 1;
  press("Apply");
  await until(() => files.sent.length === count && !button("OK").disabled && button("Apply").disabled);
  return files.sent[count - 1];
}
/** The table to set rules in, in the project. */
const inProject = () => press("This Project", document.querySelector(`[data-key="${RULES}"]`)!);
const changeOf = (layer: SettingLayer, key: string, entry: string, value: SettingValueDto | null): SettingChangeDto => ({ layer, key, entry, value });

it("a_rule_is_set_for_the_user_and_its_default_needs_no_entry", async () => {
  const { files } = await opened();
  expect(shown(UNUSED)).toBe("Warning (Default)");
  expect(document.querySelector('[data-entry="commands"]')).toBeNull();
  choose(UNUSED, "Off");
  click(box("modeling"));
  expect((await apply(files)).changes).toEqual([changeOf("User", RULES, UNUSED, bool(false)), changeOf("User", GROUPS, "modeling", bool(false))]);
  expect(said(UNUSED)).toContain("Set in your settings");
  choose(UNUSED, "Warning");
  click(box("modeling"));
  expect((await apply(files)).changes).toEqual([changeOf("User", RULES, UNUSED, null), changeOf("User", GROUPS, "modeling", null)]);
});

it("the_project_keeps_a_default_against_the_user", async () => {
  const files = new Files();
  files.entries = [at("User", RULES, UNUSED, bool(false)), at("User", GROUPS, "modeling", bool(false))];
  await opened(files);
  inProject();
  expect(shown(UNUSED)).toBe("Not Set (Off)");
  expect(said(UNUSED)).toContain("From your settings");
  choose(UNUSED, "Warning");
  click(box("modeling"));
  expect((await apply(files)).changes).toEqual([changeOf("Project", RULES, UNUSED, text("Warning")), changeOf("Project", GROUPS, "modeling", bool(true))]);
  // Another severity and the default again: the entry stays until it is reset.
  choose(UNUSED, "Error");
  await apply(files);
  choose(UNUSED, "Warning");
  expect((await apply(files)).changes).toEqual([changeOf("Project", RULES, UNUSED, text("Warning"))]);
  press("For Me", document.querySelector(`[data-key="${RULES}"]`)!);
  expect(said(UNUSED)).toContain("The project uses: Warning");
  inProject();
  press("Reset", row(UNUSED)!);
  await until(() => document.activeElement === select(UNUSED));
  expect(shown(UNUSED)).toBe("Not Set (Off)");
  expect((await apply(files)).changes).toEqual([changeOf("Project", RULES, UNUSED, null)]);
  // Back to no entry there is nothing to save.
  choose(UNUSED, "Info");
  choose(UNUSED, "");
  expect(button("Apply").disabled).toBe(true);
});

it("a_project_sets_a_default_that_counts_already", async () => {
  const { files } = await opened();
  inProject();
  expect(shown(UNUSED)).toBe("Not Set (Warning)");
  choose(UNUSED, "Warning");
  expect(shown(UNUSED)).toBe("Warning (Default)");
  expect(said(UNUSED)).toContain("Set in the project");
  // A group by its box, turned off and on again.
  click(box("modeling"));
  click(box("modeling"));
  expect((await apply(files)).changes).toEqual([changeOf("Project", RULES, UNUSED, text("Warning")), changeOf("Project", GROUPS, "modeling", bool(true))]);
  choose(UNUSED, "");
  press("Reset", row("modeling")!);
  expect((await apply(files)).changes).toEqual([changeOf("Project", RULES, UNUSED, null), changeOf("Project", GROUPS, "modeling", null)]);
});

const layerShown = () => words(document.querySelector(`[data-key="${RULES}"] .layers [aria-pressed="true"]`));

it("the_layer_shown_stays_when_its_last_entry_goes", async () => {
  const files = new Files();
  files.entries = [at("Project", RULES, UNUSED, text("Error"))];
  await opened(files);
  expect(layerShown()).toBe("This Project");
  press("Reset", row(UNUSED)!);
  await apply(files);
  expect(layerShown()).toBe("This Project");
  choose(UNUSED, "Info");
  expect((await apply(files)).changes).toEqual([changeOf("Project", RULES, UNUSED, text("Info"))]);
});

it("the_layer_shown_stays_when_the_project_changes_elsewhere", async () => {
  const { files } = await opened();
  choose(UNUSED, "Error");
  files.entries = [at("Project", RULES, "import.unused", bool(false))];
  await emitCore("SettingsChanged", { keys: [RULES], layers: [RULES] });
  await until(() => said("import.unused").includes("The project uses: Off"));
  expect(layerShown()).toBe("For Me");
  expect(select(UNUSED).value).toBe("Error");
});

it("a_project_that_leaves_personal_rules_out_says_so", async () => {
  const files = new Files();
  files.entries = [at("User", RULES, UNUSED, bool(false))];
  await opened(files);
  const table = document.querySelector(`[data-key="${RULES}"]`);
  expect(words(table)).not.toContain("does not use personal rule settings");
  click(document.querySelector<HTMLElement>('[data-key="diagnostics.user_rules"] input')!);
  expect(words(table)).toContain("This project does not use personal rule settings");
  inProject();
  expect(shown(UNUSED)).toBe("Not Set (Warning)");
  expect(said(UNUSED)).not.toContain("From your settings");
  expect((await apply(files)).changes).toEqual([{ layer: "Project", key: "diagnostics.user_rules", entry: null, value: bool(false) }]);
});

it("a_project_without_personal_rules_ignores_the_empty_prefix_of_the_user", async () => {
  const EMPTY = "diagnostics.allow_unused_empty_prefix";
  const files = new Files();
  files.sets = [{ layer: "User", key: EMPTY, value: bool(true) }];
  await opened(files);
  row(UNUSED);
  const option = () => document.querySelector<HTMLElement>(`[data-key="${EMPTY}"]`)!;
  const tick = () => option().querySelector<HTMLInputElement>("input")!;
  expect(words(option())).not.toContain("does not use personal rule settings");
  click(document.querySelector<HTMLElement>('[data-key="diagnostics.user_rules"] input')!);
  expect(words(option())).toContain("This project does not use personal rule settings");
  // The layer of the rules is that of their options.
  expect(option().querySelector(".layers")).toBeNull();
  inProject();
  expect(tick().checked).toBe(false);
  expect(words(option())).not.toContain("From your settings");
  // Turned on here it is the project's own value, not the one of the user again.
  click(tick());
  expect((await apply(files)).changes).toContainEqual({ layer: "Project", key: EMPTY, entry: null, value: bool(true) });
});

it("rules_of_a_group_turned_off_keep_their_value_and_say_why", async () => {
  const files = new Files();
  files.entries = [at("Project", RULES, UNUSED, text("Error")), at("Project", GROUPS, "prefixes", bool(false))];
  await opened(files);
  expect(select(UNUSED).disabled).toBe(true);
  expect(select(UNUSED).value).toBe("Error");
  const about = (select(UNUSED).getAttribute("aria-describedby") ?? "").split(" ").map((id) => words(document.getElementById(id)));
  expect(about).toContain("The group is turned off");
  click(box("prefixes"));
  expect(select(UNUSED).disabled).toBe(false);
});

it("learn_more_opens_the_page_of_a_rule_from_the_dialog", async () => {
  app.info = { ...app.info, developer: true };
  await opened();
  const hrefs: unknown[] = [];
  mockIPC((cmd, args) => {
    if (cmd === "open_link") hrefs.push((args as { href: string }).href);
    return null;
  });
  const link = row(UNUSED)!.querySelector<HTMLElement>("[role=link]")!;
  expect(link.getAttribute("aria-label")).toBe("Learn More: Unused prefix");
  click(link);
  await until(() => hrefs.length === 1);
  expect(hrefs).toEqual(["http://127.0.0.1:4321/noesis/problems/prefix-unused/"]);
  const about = select(UNUSED).getAttribute("aria-describedby")!.split(" ").map((id) => words(document.getElementById(id)));
  expect(about[0]).toBe("A prefix no IRI of the document starts with.");
  expect(about.join(" ")).not.toContain("Learn More");
});

it("a_value_of_this_computer_shows_and_can_be_removed", async () => {
  const files = new Files();
  files.entries = [at("Project", RULES, UNUSED, text("Error")), at("ProjectLocal", RULES, UNUSED, bool(false)), at("ProjectLocal", GROUPS, "modeling", bool(false))];
  files.problems = [{ layer: "ProjectLocal", key: RULES, entry: "import.unused" }];
  await opened(files);
  expect(said(UNUSED)).toContain("Only on this computer: Off");
  expect(said("modeling")).toContain("Only on this computer: Off");
  expect(said("import.unused")).toContain("On this computer: does not fit");
  for (const name of [UNUSED, "import.unused"]) click(row(name)!.querySelector<HTMLElement>('[aria-label$="on This Computer"]')!);
  expect(said(UNUSED)).not.toContain("Only on this computer");
  expect((await apply(files)).changes).toEqual([changeOf("ProjectLocal", RULES, UNUSED, null), changeOf("ProjectLocal", RULES, "import.unused", null)]);
});

it("the_removal_of_a_value_of_this_computer_can_be_taken_back", async () => {
  const files = new Files();
  files.entries = [at("ProjectLocal", RULES, UNUSED, bool(false))];
  await opened(files);
  press("Reset", row(UNUSED)!);
  expect(said(UNUSED)).toContain("Goes with Apply: the value on this computer (Off)");
  await until(() => document.activeElement === select(UNUSED));
  press("Keep", row(UNUSED)!);
  expect(said(UNUSED)).toContain("Only on this computer: Off");
  expect(said(UNUSED)).not.toContain("Goes with Apply");
  expect(button("Apply").disabled).toBe(true);
});

it("a_file_that_cannot_be_changed_offers_no_reset_of_its_values", async () => {
  const files = new Files();
  files.entries = [at("ProjectLocal", RULES, UNUSED, bool(false))];
  files.problems = [
    { layer: "ProjectLocal", key: RULES, entry: "import.unused" },
    { layer: "Project", key: RULES, entry: null },
    { layer: "User", key: GROUPS, entry: null },
  ];
  files.locked = ["Project", "ProjectLocal"];
  await opened(files);
  expect(said(UNUSED)).toContain("Only on this computer: Off");
  const resets = (within: Element | null) => [...within!.querySelectorAll("button")].filter((b) => words(b) === "Reset").length;
  expect([resets(row(UNUSED)), resets(row("import.unused"))]).toEqual([0, 0]);
  // Of the tables as a whole only that of the user, whose file can be changed.
  expect(resets(document.querySelector(`[data-key="${RULES}"] > .about`))).toBe(1);
});

it("entries_that_name_no_rule_are_listed_and_removed", async () => {
  const files = new Files();
  files.entries = [at("Project", RULES, "no.such", bool(false)), at("User", GROUPS, "nothing", bool(false))];
  files.problems = [
    { layer: "Project", key: RULES, entry: "no.such" },
    { layer: "User", key: GROUPS, entry: "nothing" },
  ];
  await opened(files);
  expect(said("no.such")).toContain("In the project: does not fit");
  press("Reset", row("no.such")!);
  expect(row("no.such")).toBeNull();
  await until(() => document.activeElement === document.querySelector('[role="dialog"]'));
  press("Reset", row("nothing")!);
  expect((await apply(files)).changes).toEqual([changeOf("Project", RULES, "no.such", null), changeOf("User", GROUPS, "nothing", null)]);
});

it("a_rule_changed_elsewhere_says_so_and_can_be_taken_over", async () => {
  const { files } = await opened();
  choose(UNUSED, "Error");
  files.entries = [at("User", RULES, UNUSED, bool(false)), at("User", RULES, "import.unused", text("Info"))];
  await emitCore("SettingsChanged", { keys: [RULES], layers: [RULES] });
  await until(() => said(UNUSED).includes("Changed elsewhere: Off"));
  expect(select("import.unused").value).toBe("Info");
  expect(words(document.querySelector(".elsewhere"))).toContain("Unused");
  press("Use That Value", row(UNUSED)!);
  expect(select(UNUSED).value).toBe("Off");
  expect(button("Apply").disabled).toBe(true);
});

it("the_search_finds_rules_by_id_and_title", async () => {
  await opened();
  const search = document.querySelector<HTMLInputElement>("input[placeholder]")!;
  const find = (query: string) => {
    search.value = query;
    search.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    return listed();
  };
  const all = core.CATALOG.filter((group) => group.switchable).flatMap((group) => group.rules).length;
  expect(find("")).toHaveLength(all);
  expect(find(UNUSED)).toEqual([UNUSED]);
  expect(words(document.querySelector('[role="status"]'))).toContain("1");
  expect(find("P06")).toHaveLength(core.CATALOG.flatMap((group) => group.rules).filter((rule) => rule.pitfall === "P06").length);
  // The heading of a group brings all of its rules.
  expect(find("Modeling (OOPS!)")).toEqual(core.CATALOG.find(({ id }) => id === "modeling")!.rules.map(({ id }) => id));
  expect(find("suppressed problems")).toEqual([]);
  expect(document.querySelector("#suppressed-title")).not.toBeNull();
  expect(words(document.querySelector('[role="status"]'))).toContain("1");
});

it("the_dialog_opens_at_a_rule_once", async () => {
  const { ws: w } = await opened(new Files(), (w) => w.editRule(UNUSED));
  await until(() => document.activeElement === select(UNUSED));
  expect([w.settingsPage, w.settingsRule]).toEqual(["inspections", null]);
  click(document.querySelector<HTMLElement>('[data-page="cache"]')!);
  const page = document.querySelector<HTMLElement>('[data-page="inspections"]')!;
  page.focus();
  click(page);
  await until(() => select(UNUSED) !== null);
  expect(document.activeElement).toBe(page);
});

const entries = () => [...document.querySelectorAll<HTMLElement>("[data-suppressed]")];

it("choosing_a_rule_does_not_switch_it_nor_switching_choose_it", async () => {
  const { files } = await opened();
  click(item(UNUSED)!.querySelector<HTMLElement>(".name")!);
  expect(chosen()).toBe(`rule:${UNUSED}`);
  expect(box(UNUSED).checked).toBe(true);
  expect(button("Apply").disabled).toBe(true);
  click(box("import.unused"));
  expect(chosen()).toBe(`rule:${UNUSED}`);
  expect([item("import.unused")!.getAttribute("aria-checked"), item(UNUSED)!.getAttribute("aria-checked")]).toEqual(["false", "true"]);
  expect((await apply(files)).changes).toEqual([changeOf("User", RULES, "import.unused", bool(false))]);
});

it("a_rule_switched_on_again_has_its_severity_back", async () => {
  const files = new Files();
  files.entries = [at("User", RULES, UNUSED, text("Error")), at("User", RULES, "import.unused", bool(false))];
  await opened(files);
  click(box(UNUSED));
  expect(shown(UNUSED)).toBe("Off");
  click(box(UNUSED));
  expect(shown(UNUSED)).toBe("Error");
  expect(button("Apply").disabled).toBe(true);
  click(box("import.unused"));
  expect(shown("import.unused")).toBe("Warning (Default)");
  // In the project, without an entry before: none again. One the user turned off gets a severity there.
  click(box("import.unused"));
  inProject();
  click(box(UNUSED));
  click(box(UNUSED));
  expect(shown(UNUSED)).toBe("Not Set (Error)");
  expect(button("Apply").disabled).toBe(true);
  click(box("import.unused"));
  expect((await apply(files)).changes).toEqual([changeOf("Project", RULES, "import.unused", text("Warning"))]);
});

it("a_rule_shows_its_reason_an_example_and_its_options", async () => {
  await opened();
  expect(said("modeling.class-cycle")).toContain("Classes that are subclasses of each other are equivalent");
  expect(row("modeling.class-cycle")!.querySelector("pre")!.textContent).toBe(core.CATALOG.flatMap(({ rules }) => rules).find(({ id }) => id === "modeling.class-cycle")!.example!.found);
  expect(document.querySelector('[data-key="diagnostics.allow_unused_empty_prefix"]')).toBeNull();
  expect(row(UNUSED)!.querySelector('[data-key="diagnostics.allow_unused_empty_prefix"] input')).not.toBeNull();
  // The search finds the rule by its option.
  const search = document.querySelector<HTMLInputElement>("input[placeholder]")!;
  search.value = "allow_unused_empty";
  search.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
  expect(listed()).toEqual([UNUSED]);
});

it("the_tree_of_rules_goes_by_keys", async () => {
  const { files } = await opened();
  const key = (name: string) => pressAt(tree(), { key: name });
  tree().focus();
  key("Home");
  expect(chosen()).toBe("group:syntax");
  key("ArrowDown");
  expect(chosen()).toBe("rule:syntax.parse-error");
  expect(tree().getAttribute("aria-activedescendant")).toBe(item("syntax.parse-error")!.id);
  key("ArrowLeft");
  key("ArrowLeft");
  expect(item("syntax.parse-error")).toBeNull();
  expect(item("syntax")!.getAttribute("aria-expanded")).toBe("false");
  key(" ");
  expect(box("syntax").checked).toBe(false);
  key("ArrowDown");
  expect(chosen()).toBe("group:imports");
  key("ArrowRight");
  expect(chosen()).toBe("rule:import.unresolved");
  key(" ");
  expect(box("import.unresolved").checked).toBe(false);
  expect(document.activeElement).toBe(tree());
  key("Enter");
  expect(document.activeElement).toBe(select("import.unresolved"));
  tree().focus();
  key("End");
  expect(chosen()).toBe(`rule:${listed().at(-1)}`);
  expect((await apply(files)).changes).toEqual([changeOf("User", GROUPS, "syntax", bool(false)), changeOf("User", RULES, "import.unresolved", bool(false))]);
});

it("the_chosen_group_takes_the_place_of_its_folded_rule", async () => {
  await opened();
  row(UNUSED);
  click(item("prefixes")!.querySelector<HTMLElement>(".fold")!);
  expect(chosen()).toBe("group:prefixes");
  expect(listed()).not.toContain(UNUSED);
  // What is found shows, folded or not.
  filter("unused prefix");
  expect(listed()).toEqual([UNUSED]);
});

it("the_filter_finds_rules_by_words_and_severity", async () => {
  const files = new Files();
  files.entries = [at("User", RULES, UNUSED, text("Error")), at("User", RULES, "import.unused", bool(false))];
  files.userRules = false;
  await opened(files);
  press("For Me", document.querySelector(`[data-key="${RULES}"]`)!);
  filter(".unused");
  expect(listed()).toEqual(["import.unused", UNUSED]);
  severity("Error");
  expect(listed()).toEqual([UNUSED]);
  severity("Off");
  expect(listed()).toEqual(["import.unused", UNUSED]);
  severity("Error");
  expect(listed()).toEqual(["import.unused"]);
  // In the project, which leaves out what the user says, they have other severities.
  severity("Error");
  inProject();
  expect(listed()).toEqual([]);
});

it("a_rule_switched_stays_under_the_severity_filter", async () => {
  await opened();
  severity("Warning");
  const before = listed();
  expect(before).toContain(UNUSED);
  click(box(UNUSED));
  expect(listed()).toEqual(before);
  severity("Warning");
  severity("Warning");
  expect(listed()).toEqual(before.filter((rule) => rule !== UNUSED));
});

it("a_filter_without_rules_says_so_and_can_be_cleared", async () => {
  await opened();
  row(UNUSED);
  filter("no such rule");
  expect(listed()).toEqual([]);
  expect(words(document.querySelector(".rules"))).toContain("No Rule Matches the Filter");
  expect(document.querySelector("[data-rule]")).toBeNull();
  press("Show Everything", document.querySelector(".rules")!);
  expect(chosen()).toBe(`rule:${UNUSED}`);
  expect(document.activeElement).toBe(document.querySelector(".rules .filter input"));
});

it("escape_clears_the_filter_of_the_rules_before_it_closes", async () => {
  await opened();
  filter("unused");
  const field = document.querySelector<HTMLInputElement>(".rules .filter input")!;
  field.focus();
  pressAt(field, { key: "Escape" });
  expect(field.value).toBe("");
  expect(closed).toBe(0);
  // Enter goes on to what was found; it does not save.
  filter("unused prefix");
  pressAt(field, { key: "Enter" });
  expect(document.activeElement).toBe(tree());
  expect(closed).toBe(0);
  field.focus();
  pressAt(field, { key: "Escape" });
  pressAt(field, { key: "Escape" });
  expect(closed).toBe(1);
});

it("the_filter_of_the_rules_looks_in_the_words_shown", async () => {
  await opened();
  speak("German");
  filter("unbenutztes präfix");
  expect(listed()).toEqual([UNUSED]);
  filter("unused prefix");
  expect(listed()).toEqual([]);
});

it("a_change_elsewhere_keeps_the_chosen_rule_and_the_filter", async () => {
  const { files } = await opened();
  click(item("imports")!.querySelector<HTMLElement>(".fold")!);
  row(UNUSED);
  files.entries = [at("User", RULES, UNUSED, bool(false))];
  await emitCore("SettingsChanged", { keys: [RULES], layers: [RULES] });
  await until(() => !box(UNUSED).checked);
  expect([chosen(), item("import.unused")]).toEqual([`rule:${UNUSED}`, null]);
  filter("prefix");
  severity("Warning");
  const before = listed();
  files.entries = [at("User", RULES, before[0], bool(false))];
  await emitCore("SettingsChanged", { keys: [RULES], layers: [RULES] });
  await until(() => !box(before[0]).checked);
  expect(listed()).toEqual(before);
});

it("a_locked_file_shows_its_rules_and_switches_none", async () => {
  const files = new Files();
  files.locked = ["User"];
  await opened(files);
  filter("unused prefix");
  expect(words(document.querySelector(`[data-key="${RULES}"] > .about`))).toContain("broken");
  expect([box(UNUSED).disabled, box("prefixes").disabled, select(UNUSED).disabled]).toEqual([true, true, true]);
  expect(item(UNUSED)!.getAttribute("aria-disabled")).toBe("true");
  tree().focus();
  pressAt(tree(), { key: " " });
  expect(box(UNUSED).checked).toBe(true);
  expect(button("Apply").disabled).toBe(true);
});

it("a_rule_changed_elsewhere_too_is_marked_in_the_tree", async () => {
  const { files } = await opened();
  click(box(UNUSED));
  row("import.unused");
  expect(item(UNUSED)!.querySelector(".mark")).toBeNull();
  files.entries = [at("User", RULES, UNUSED, text("Info"))];
  await emitCore("SettingsChanged", { keys: [RULES], layers: [RULES] });
  await until(() => item(UNUSED)!.querySelector(".mark") !== null);
  expect(item(UNUSED)!.querySelector(".mark")!.getAttribute("aria-label")).toBe("Changed elsewhere: Info");
  press("Use That Value", row(UNUSED)!);
  expect(item(UNUSED)!.querySelector(".mark")).toBeNull();
  expect(box(UNUSED).checked).toBe(true);
});

it("a_wrong_entry_of_a_rule_is_marked_in_the_tree", async () => {
  const files = new Files();
  files.entries = [at("ProjectLocal", RULES, "import.unused", bool(false))];
  files.problems = [
    { layer: "Project", key: RULES, entry: UNUSED },
    { layer: "User", key: GROUPS, entry: "modeling" },
  ];
  await opened(files);
  const mark = (name: string) => item(name)!.querySelector(".mark")?.getAttribute("aria-label");
  expect(mark(UNUSED)).toBe("In the project: does not fit");
  expect(mark("modeling")).toBe("In your settings: does not fit");
  expect(mark("import.unused")).toBe("Only on this computer: Off");
  expect(mark("import.unresolved")).toBeUndefined();
});

it("rule_changes_of_a_closed_project_do_not_reach_the_next", async () => {
  const { files, ws: w } = await opened();
  click(box("import.unused"));
  inProject();
  click(box(UNUSED));
  row(UNUSED);
  files.project = "/q";
  w.project = { ...w.project!, root: "/q" };
  await until(() => box(UNUSED).checked);
  expect(chosen()).toBe(`rule:${UNUSED}`);
  expect((await apply(files)).changes).toEqual([changeOf("User", RULES, "import.unused", bool(false))]);
});

it("a_rule_of_a_group_turned_off_offers_to_turn_it_on", async () => {
  const files = new Files();
  files.entries = [at("User", GROUPS, "prefixes", bool(false))];
  await opened(files, (w) => w.editRule(UNUSED));
  const on = () => button("Turn On the Group", row(UNUSED)!);
  await until(() => document.activeElement === on());
  click(on());
  await until(() => document.activeElement === select(UNUSED));
  expect(box("prefixes").checked).toBe(true);
});

it("enter_without_a_rule_in_the_tree_does_not_save", async () => {
  const { files } = await opened();
  choose(UNUSED, "Error");
  const field = document.querySelector<HTMLInputElement>(".rules .filter input")!;
  field.focus();
  filter("no such rule");
  pressAt(field, { key: "Enter" });
  expect(document.activeElement).toBe(field);
  pressAt(document.activeElement!, { key: "Enter" });
  tree().focus();
  pressAt(tree(), { key: "Enter" });
  expect([closed, files.sent.length]).toEqual([0, 0]);
  expect(button("Apply").disabled).toBe(false);
});

it("a_rule_or_group_switched_off_and_on_leaves_its_entry_as_the_file_has_it", async () => {
  const files = new Files();
  const [RULE, OTHER] = ["import.unused", "import.unresolved"];
  files.entries = [
    at("User", RULES, UNUSED, text("Warning")),
    at("User", GROUPS, "prefixes", bool(true)),
    at("Project", RULES, UNUSED, bool(true)),
  ];
  files.problems = [
    { layer: "User", key: RULES, entry: RULE },
    { layer: "User", key: GROUPS, entry: "modeling" },
    { layer: "Project", key: RULES, entry: OTHER },
    { layer: "Project", key: GROUPS, entry: "modeling" },
  ];
  await opened(files);
  const twice = (name: string) => {
    click(box(name));
    expect([name, box(name).checked, button("Apply").disabled]).toEqual([name, false, false]);
    click(box(name));
    expect([name, box(name).checked, button("Apply").disabled]).toEqual([name, true, true]);
  };
  press("For Me", document.querySelector(`[data-key="${RULES}"]`)!);
  for (const name of [UNUSED, RULE, "prefixes", "modeling"]) twice(name);
  expect(said(RULE)).toContain("In your settings: does not fit");
  inProject();
  for (const name of [UNUSED, OTHER, "modeling"]) twice(name);
  expect(said(OTHER)).toContain("In the project: does not fit");
  expect(said("modeling")).toContain("In the project: does not fit");
});

it("a_rule_off_before_the_project_switched_on_and_off_there_leaves_the_project_without_an_entry", async () => {
  const files = new Files();
  const OTHER = "import.unused";
  files.entries = [at("User", RULES, UNUSED, bool(false)), at("Project", RULES, OTHER, bool(false))];
  await opened(files);
  inProject();
  for (const name of [UNUSED, OTHER]) {
    expect([name, box(name).checked]).toEqual([name, false]);
    click(box(name));
    expect([name, box(name).checked, button("Apply").disabled]).toEqual([name, true, false]);
    click(box(name));
    expect([name, box(name).checked, button("Apply").disabled]).toEqual([name, false, true]);
  }
  expect(shown(UNUSED)).toBe("Not Set (Off)");
  // Chosen in the field, off is said for the project.
  choose(UNUSED, "Off");
  expect((await apply(files)).changes).toEqual([changeOf("Project", RULES, UNUSED, bool(false))]);
});

it("a_severity_chosen_and_chosen_back_leaves_the_entry_as_the_file_has_it", async () => {
  const files = new Files();
  const RULE = "import.unresolved";
  files.entries = [at("User", RULES, UNUSED, bool(true)), at("Project", RULES, UNUSED, bool(true))];
  files.problems = [
    { layer: "User", key: RULES, entry: RULE },
    { layer: "Project", key: RULES, entry: RULE },
  ];
  await opened(files);
  const there = (name: string) => {
    const before = select(name).value;
    for (const [value, changed] of [["Info", true], [before, false]] as const) {
      choose(name, value);
      expect([name, select(name).value, button("Apply").disabled]).toEqual([name, value, !changed]);
    }
  };
  press("For Me", document.querySelector(`[data-key="${RULES}"]`)!);
  for (const name of [UNUSED, RULE, "prefix.unused"]) there(name);
  inProject();
  for (const name of [UNUSED, RULE, "prefix.unused"]) there(name);
});

const EMPTY_PREFIX = "diagnostics.allow_unused_empty_prefix";

it("a_changed_option_of_a_rule_can_be_given_up_once_its_file_is_locked", async () => {
  const { files } = await opened();
  click(row(UNUSED)!.querySelector<HTMLElement>(`[data-key="${EMPTY_PREFIX}"] input`)!);
  row("import.unused");
  files.locked = ["User"];
  await emitCore("SettingsChanged", { keys: [RULES], layers: [RULES] });
  await until(() => box(UNUSED).disabled);
  expect(button("Apply").disabled).toBe(true);
  press("Discard Change", document.querySelector(`[data-key="${RULES}"] > .about`)!);
  expect(row(UNUSED)!.querySelector<HTMLInputElement>(`[data-key="${EMPTY_PREFIX}"] input`)!.checked).toBe(false);
  expect(document.querySelector(".elsewhere")).toBeNull();
  expect([...document.querySelectorAll("button")].some((b) => words(b) === "Discard Change")).toBe(false);
});

it("a_rule_whose_option_changed_elsewhere_too_is_marked_in_the_tree", async () => {
  const { files } = await opened();
  click(row(UNUSED)!.querySelector<HTMLElement>(`[data-key="${EMPTY_PREFIX}"] input`)!);
  row("import.unused");
  files.sets = [{ layer: "User", key: EMPTY_PREFIX, value: bool(false) }];
  await emitCore("SettingsChanged", { keys: [EMPTY_PREFIX], layers: [EMPTY_PREFIX] });
  await until(() => item(UNUSED)!.querySelector(".mark") !== null);
  expect(item(UNUSED)!.querySelector(".mark")!.getAttribute("aria-label")).toBe("Changed elsewhere: Off");
});

it("a_folded_group_is_chosen_for_its_rule_once_the_filter_goes", async () => {
  await opened();
  const fold = () => click(item("prefixes")!.querySelector<HTMLElement>(".fold")!);
  fold();
  filter("unused prefix");
  click(item(UNUSED)!.querySelector<HTMLElement>(".name")!);
  filter("");
  expect([chosen(), item(UNUSED)]).toEqual(["group:prefixes", null]);
  fold();
  expect(chosen()).toBe(`rule:${UNUSED}`);
});

it("the_filter_for_off_shows_the_rules_of_a_group_turned_off", async () => {
  const files = new Files();
  files.entries = [at("User", RULES, "import.unused", bool(false)), at("User", RULES, UNUSED, text("Error")), at("User", GROUPS, "prefixes", bool(false))];
  await opened(files);
  const prefixes = core.CATALOG.find(({ id }) => id === "prefixes")!.rules.map(({ id }) => id);
  severity("Off");
  expect(listed()).toEqual(["import.unused", ...prefixes]);
  // The group turned on keeps them there until the filter changes.
  click(box("prefixes"));
  expect(listed()).toEqual(["import.unused", ...prefixes]);
  severity("Off");
  severity("Error");
  expect(listed()).toContain(UNUSED);
  click(box("prefixes"));
  severity("Error");
  severity("Error");
  expect(listed()).not.toContain(UNUSED);
});

it("the_tree_tells_why_a_rule_is_off_and_that_a_group_has_none_on", async () => {
  const files = new Files();
  const imports = core.CATALOG.find(({ id }) => id === "imports")!.rules;
  files.entries = [at("User", GROUPS, "prefixes", bool(false)), ...imports.map(({ id }) => at("User", RULES, id, bool(false)))];
  await opened(files);
  const why = (name: string) => words(document.getElementById(item(name)!.getAttribute("aria-describedby") ?? ""));
  expect([why(UNUSED), why("prefixes"), why("imports"), why("modeling")]).toEqual(["The group is turned off", "", "Every rule of the group is turned off", ""]);
  expect(item("imports")!.getAttribute("aria-checked")).toBe("true");
  // A filter leaves out rules, it turns none off.
  click(box(imports[0].id));
  filter(imports[1].id);
  expect(why("imports")).toBe("");
  // What the filter finds nothing of is told, outside of the tree.
  const status = document.querySelector<HTMLElement>('.rules [role="status"]')!;
  expect(words(status)).toBe("");
  filter("no such rule");
  expect([words(status), status.closest('[role="tree"]')]).toEqual(["No Rule Matches the Filter", null]);
  speak("German");
  expect(words(status)).toBe("Keine Regel entspricht dem Filter");
});

it("another_rule_shows_from_its_top_and_its_examples_are_english", async () => {
  await opened();
  row(UNUSED);
  const detail = () => document.querySelector<HTMLElement>(".rules .detail")!;
  detail().scrollTop = 120;
  click(box(UNUSED));
  expect(detail().scrollTop).toBe(120);
  row("import.unused");
  expect(detail().scrollTop).toBe(0);
  speak("German");
  expect([...detail().querySelectorAll("pre")].map(({ lang }) => lang)).toEqual(["en", "en"]);
});

/** The examples shown, by the words that name them. */
const examples = () => {
  const named = (part: Element) => words(document.getElementById(part.getAttribute("aria-labelledby")!));
  const all = document.querySelector(".rules .examples");
  if (!all) return null;
  return [named(all), ...[...all.querySelectorAll("[role=group]")].map((part) => [named(part), part.querySelector("pre")!.textContent])];
};
const exampleOf = (id: string) => core.CATALOG.flatMap(({ rules }) => rules).find((rule) => rule.id === id)!.example!;

it("a_rule_shows_what_it_finds_and_the_same_corrected", async () => {
  await opened();
  const { found, corrected } = exampleOf("modeling.class-cycle");
  row("modeling.class-cycle");
  expect(examples()).toEqual(["Example", ["Wrong", found], ["Right", corrected]]);
  speak("German");
  expect(examples()).toEqual(["Beispiel", ["Falsch", found], ["Richtig", corrected]]);
});

it("the_example_of_a_rule_that_only_advises_calls_nothing_wrong", async () => {
  await opened();
  const { found, corrected } = exampleOf("annotation.missing-label");
  row("annotation.missing-label");
  expect(examples()).toEqual(["Example", ["Reported", found], ["Better", corrected]]);
  speak("German");
  expect(examples()).toEqual(["Beispiel", ["Gemeldet", found], ["Besser", corrected]]);
});

it("an_example_that_nothing_in_the_file_corrects_stands_alone", async () => {
  await opened();
  expect(exampleOf("modeling.not-on-web").corrected).toBeNull();
  row("modeling.not-on-web");
  expect(examples()).toEqual(["Example"]);
  expect(document.querySelector(".rules .examples pre")!.textContent).toBe(exampleOf("modeling.not-on-web").found);
  row("project.unreadable");
  expect(examples()).toBeNull();
});

it("the_column_of_a_rule_scrolls_by_keys_and_its_examples_are_no_stops", async () => {
  await opened();
  row("modeling.class-cycle");
  const detail = document.querySelector<HTMLElement>(".rules .detail")!;
  expect([detail.tabIndex, detail.getAttribute("role"), detail.getAttribute("aria-label")]).toEqual([0, "region", "Cycle in the class hierarchy"]);
  expect(detail.querySelector("pre[tabindex], pre [tabindex]")).toBeNull();
});

it("rule_changes_of_a_project_closed_without_another_go_and_those_of_the_user_stay", async () => {
  const { files, ws: w } = await opened();
  click(box("import.unused"));
  inProject();
  click(box(UNUSED));
  files.project = null;
  files.locked = ["Project", "ProjectLocal"];
  w.project = null;
  await until(() => box(UNUSED).disabled || layerShown() === "For Me");
  press("For Me", document.querySelector(`[data-key="${RULES}"]`)!);
  expect([box("import.unused").checked, box(UNUSED).checked]).toEqual([false, true]);
  expect((await apply(files)).changes).toEqual([changeOf("User", RULES, "import.unused", bool(false))]);
});

it("suppressions_are_marked_and_kept_until_apply", async () => {
  const files = new Files();
  files.suppressions = [
    suppressed(UNUSED, "a.ttl"),
    suppressed("import.unused", "b.ttl", { stale: msg("settings-none") }),
    suppressed(UNUSED, "c.ttl"),
    suppressed(UNUSED, "a.ttl"),
  ];
  await opened(files);
  await until(() => entries().length === 4);
  // By rule, one stop of Tab.
  expect(entries().map((e) => words(e.closest("li")!.querySelector(".file")))).toEqual(["a.ttl", "c.ttl", "a.ttl", "b.ttl"]);
  expect(entries().map((e) => e.tabIndex)).toEqual([0, -1, -1, -1]);
  entries()[0].focus();
  pressAt(entries()[0], { key: "Delete" });
  expect(words(entries()[0])).toBe("Keep");
  pressAt(entries()[0], { key: "ArrowDown" });
  expect(document.activeElement).toBe(entries()[1]);
  pressAt(entries()[1], { key: "Delete" });
  pressAt(entries()[1], { key: "Delete" });
  expect(words(entries()[1])).toBe("Unsuppress");
  press("Remove Orphaned");
  expect(words(entries()[3])).toBe("Keep");
  const sent = await apply(files);
  expect(sent.changes).toEqual([]);
  expect(sent.unsuppress.map(({ file }) => file)).toEqual(["a.ttl", "b.ttl"]);
});

const marks = () => entries().map((e) => words(e) === "Keep");

it("a_suppression_says_that_its_file_went_without_a_new_problem", async () => {
  const files = new Files();
  files.suppressions = [suppressed(UNUSED, "a.md")];
  await opened(files);
  await until(() => entries().length === 1);
  expect(document.body.textContent).not.toContain("Remove Orphaned");
  files.suppressions = [suppressed(UNUSED, "a.md", { stale: msg("settings-none") })];
  await emitCore("FilesChanged", { folders: [""], removed: [] });
  await until(() => document.body.textContent?.includes("Remove Orphaned") === true);
});

it("a_suppression_alike_stays_when_the_marked_one_goes", async () => {
  const files = new Files();
  files.suppressions = [suppressed(UNUSED, "a.ttl"), suppressed(UNUSED, "a.ttl"), suppressed(UNUSED, "a.ttl")];
  await opened(files);
  await until(() => entries().length === 3);
  click(entries()[0]);
  expect((await apply(files)).unsuppress).toHaveLength(1);
  expect(marks()).toEqual([false, false]);
  // One goes elsewhere: that was the one marked, for all one can tell.
  click(entries()[0]);
  files.suppressions = [suppressed(UNUSED, "a.ttl")];
  await emitCore("DiagnosticsChanged", ALL);
  await until(() => entries().length === 1);
  expect(marks()).toEqual([false]);
  expect(button("Apply").disabled).toBe(true);
});

it("a_suppression_no_longer_orphaned_is_kept_unless_marked_itself", async () => {
  const files = new Files();
  const orphaned = (file: string) => suppressed(UNUSED, file, { stale: msg("settings-none") });
  files.suppressions = [orphaned("a.ttl"), orphaned("b.ttl"), orphaned("c.ttl")];
  await opened(files);
  await until(() => entries().length === 3);
  click(entries()[0]);
  press("Remove Orphaned");
  expect(marks()).toEqual([true, true, true]);
  files.suppressions = [suppressed(UNUSED, "a.ttl"), suppressed(UNUSED, "b.ttl"), orphaned("c.ttl")];
  await emitCore("DiagnosticsChanged", ALL);
  await until(() => !marks()[1]);
  expect(marks()).toEqual([true, false, true]);
});

it("one_marked_itself_of_several_alike_stays_marked_when_another_goes", async () => {
  const files = new Files();
  const orphaned = suppressed(UNUSED, "a.ttl", { stale: msg("settings-none") });
  files.suppressions = [orphaned, orphaned, orphaned];
  await opened(files);
  await until(() => entries().length === 3);
  click(entries()[1]);
  press("Remove Orphaned");
  expect(marks()).toEqual([true, true, true]);
  files.suppressions = [orphaned, orphaned];
  await emitCore("DiagnosticsChanged", ALL);
  await until(() => entries().length === 2);
  expect(marks()).toEqual([true, true]);
  // Their place is there again: only what was marked by itself still goes.
  files.suppressions = [suppressed(UNUSED, "a.ttl"), suppressed(UNUSED, "a.ttl")];
  await emitCore("DiagnosticsChanged", ALL);
  await until(() => marks().includes(false));
  expect(marks()).toEqual([true, false]);
});

it("the_focus_goes_on_when_its_suppression_is_gone", async () => {
  const files = new Files();
  const of = (...names: string[]) => names.map((file) => suppressed(UNUSED, file));
  files.suppressions = of("a.ttl", "b.ttl", "c.ttl", "d.ttl");
  await opened(files);
  await until(() => entries().length === 4);
  const read = async (...names: string[]) => {
    files.suppressions = of(...names);
    await emitCore("DiagnosticsChanged", ALL);
    await until(() => entries().length === names.length);
  };
  const focused = () => words(document.activeElement?.closest("li")?.querySelector(".file") ?? null);
  entries()[1].focus();
  await read("a.ttl", "c.ttl", "d.ttl");
  await until(() => focused() === "c.ttl");
  await read("a.ttl");
  await until(() => focused() === "a.ttl");
  await read();
  await until(() => document.activeElement?.id === "suppressed-title");
});

it("suppressions_that_cannot_be_read_can_be_read_again", async () => {
  const files = new Files();
  files.unreadable = true;
  await opened(files);
  await until(() => document.querySelector(".suppressed .error") !== null);
  choose(UNUSED, "Off");
  expect(button("Apply").disabled).toBe(false);
  files.unreadable = false;
  press("Try Again");
  await until(() => words(document.querySelector(".suppressed")).includes("No problem is suppressed"));
  files.suppressions = [suppressed(UNUSED, "a.ttl")];
  await emitCore("DiagnosticsChanged", ALL);
  await until(() => entries().length === 1);
});

const list = () => document.querySelector<HTMLElement>('[role="listbox"]');
const severities = () => [...document.querySelectorAll<HTMLElement>('[role="listbox"] [role="option"]')];
/** The entry of the open list the keys are at. */
const marked = () => words(document.getElementById(document.activeElement?.getAttribute("aria-activedescendant") ?? ""));
/** Presses `key` where the focus is; whether it was taken. */
function key(name: string, more: KeyboardEventInit = {}) {
  const event = new KeyboardEvent("keydown", { key: name, bubbles: true, cancelable: true, ...more });
  document.activeElement!.dispatchEvent(event);
  flushSync();
  return event.defaultPrevented;
}
const markup = (icon: string) => Object.assign(document.createElement("i"), { innerHTML: icon }).innerHTML;
const signOf = (element: Element) => element.querySelector("svg")!.outerHTML;

it("the_severity_and_its_choices_show_the_signs_of_the_problems", async () => {
  const files = new Files();
  files.entries = [at("User", RULES, UNUSED, text("WeakWarning"))];
  await opened(files);
  const SIGNS = [icons.prohibit, SEVERITY_ICON.Info, SEVERITY_ICON.WeakWarning, SEVERITY_ICON.Warning, SEVERITY_ICON.Error].map(markup);
  expect(signOf(select(UNUSED))).toBe(SIGNS[2]);
  click(select(UNUSED));
  expect(severities().map(words)).toEqual(["Off", "Info", "Weak Warning", "Warning (Default)", "Error"]);
  expect(severities().map(signOf)).toEqual(SIGNS);
  expect(severities().map((entry) => entry.getAttribute("aria-selected"))).toEqual(["false", "false", "true", "false", "false"]);
  click(severityOption("Off"));
  expect(list()).toBeNull();
  expect(signOf(select(UNUSED))).toBe(SIGNS[0]);
  // Not set in the project: the sign of what counts then.
  click(select(UNUSED));
  click(severityOption("Error"));
  inProject();
  expect(shown(UNUSED)).toBe("Not Set (Error)");
  expect(signOf(select(UNUSED))).toBe(SIGNS[4]);
  click(select(UNUSED));
  expect(severities().map(words)).toEqual(["Not Set (Error)", "Off", "Info", "Weak Warning", "Warning (Default)", "Error"]);
  expect(severities().map(signOf)).toEqual([SIGNS[4], ...SIGNS]);
});

it("the_severity_is_set_by_keys", async () => {
  await opened();
  select(UNUSED).focus();
  // Shut, the keys set it at once.
  key("ArrowDown");
  expect([shown(UNUSED), list()]).toEqual(["Error", null]);
  key("ArrowDown");
  expect(shown(UNUSED)).toBe("Error");
  key("Home");
  expect(shown(UNUSED)).toBe("Off");
  key("w");
  expect(shown(UNUSED)).toBe("Weak Warning");
  key("w");
  expect(shown(UNUSED)).toBe("Warning (Default)");
  expect(key("w", { ctrlKey: true })).toBe(false);
  expect(shown(UNUSED)).toBe("Warning (Default)");
  // Open, they only move.
  for (const [name, more] of [["Enter", {}], [" ", {}], ["F4", {}], ["ArrowDown", { altKey: true }]] as const) {
    key(name, more);
    expect([name, select(UNUSED).getAttribute("aria-expanded"), marked()]).toEqual([name, "true", "Warning (Default)"]);
    key("ArrowUp");
    expect([marked(), shown(UNUSED)]).toEqual(["Weak Warning", "Warning (Default)"]);
    // Shuts the list alone, and leaves the severity.
    key("Escape");
    expect([list(), shown(UNUSED)]).toEqual([null, "Warning (Default)"]);
    expect(document.activeElement).toBe(select(UNUSED));
  }
  key("Enter");
  key("End");
  key("Enter");
  expect([list(), shown(UNUSED)]).toEqual([null, "Error"]);
  key("Enter");
  key("i");
  // Goes on to the next control.
  key("Tab");
  expect([list(), shown(UNUSED)]).toEqual([null, "Info"]);
  expect(closed).toBe(0);
});

it("the_severity_names_itself_and_its_list", async () => {
  await opened();
  expect(words(select(UNUSED).labels[0])).toBe("Severity");
  expect(select(UNUSED).getAttribute("aria-expanded")).toBe("false");
  click(select(UNUSED));
  expect(select(UNUSED).getAttribute("aria-controls")).toBe(list()!.id);
  expect(list()!.getAttribute("aria-label")).toBe("Severity");
});

it("the_list_of_severities_shuts_once_nothing_can_be_set", async () => {
  const { files } = await opened();
  inProject();
  click(select(UNUSED));
  expect(list()).not.toBeNull();
  files.locked = ["Project"];
  await emitCore("SettingsChanged", { keys: [RULES], layers: [RULES] });
  await until(() => select(UNUSED).disabled);
  expect(list()).toBeNull();
});

it("a_click_on_the_severity_gives_it_the_focus", async () => {
  await opened();
  select(UNUSED);
  // WebKit gives a pressed button no focus.
  button("Cancel").focus();
  click(select(UNUSED));
  expect(document.activeElement).toBe(select(UNUSED));
  // Shuts the list alone, not the dialog.
  key("Escape");
  expect([list(), closed]).toEqual([null, 0]);
});

it("a_word_typed_finds_its_severity", async () => {
  speak("German");
  await opened();
  select(UNUSED).focus();
  /** When the next key is pressed, in milliseconds. */
  let now = 0;
  const type = (word: string) => {
    for (const letter of word) {
      const event = new KeyboardEvent("keydown", { key: letter, bubbles: true, cancelable: true });
      Object.defineProperty(event, "timeStamp", { value: (now += 100) });
      document.activeElement!.dispatchEvent(event);
      flushSync();
      // Else the browser would press the field with a space.
      expect([word, letter, event.defaultPrevented]).toEqual([word, letter, true]);
    }
  };
  for (const [word, found] of [
    ["fehler", "Fehler"],
    ["warnung", "Warnung (Standard)"],
    ["Schwache Warnung", "Schwache Warnung"],
    ["aus", "Aus"],
  ]) {
    now += 2000;
    type(word);
    expect([word, shown(UNUSED), list()]).toEqual([word, found, null]);
  }
  // The same in the open list, where a space types on as well.
  now += 2000;
  type(" ");
  type("schwache w");
  expect([marked(), shown(UNUSED)]).toEqual(["Schwache Warnung", "Aus"]);
  key("Escape");
  // Within a word a space never opens the list, whatever is found.
  now += 2000;
  type("f x");
  expect([shown(UNUSED), list()]).toEqual(["Fehler", null]);
});

it("the_list_of_severities_shuts_once_another_one_is_set", async () => {
  const { files } = await opened();
  click(select(UNUSED));
  expect(marked()).toBe("Warning (Default)");
  files.entries = [at("User", RULES, UNUSED, text("Error"))];
  await emitCore("SettingsChanged", { keys: [RULES], layers: [RULES] });
  await until(() => shown(UNUSED) === "Error");
  expect(list()).toBeNull();
  key("Tab");
  expect(shown(UNUSED)).toBe("Error");
});

it("only_tab_alone_or_with_shift_takes_the_marked_severity", async () => {
  await opened();
  select(UNUSED).focus();
  for (const [more, found] of [
    [{ ctrlKey: true }, "Warning (Default)"],
    [{}, "Error"],
    [{ shiftKey: true }, "Off"],
  ] as const) {
    key("F4");
    key(found === "Off" ? "Home" : "End");
    // The focus goes on.
    expect(key("Tab", more)).toBe(false);
    expect(shown(UNUSED)).toBe(found);
    if ("ctrlKey" in more) key("Escape");
    expect(list()).toBeNull();
  }
});

it("a_severity_looked_at_or_chosen_again_changes_nothing", async () => {
  await opened();
  click(select(UNUSED));
  key("ArrowUp");
  key("Escape");
  expect([list(), button("Apply").disabled]).toEqual([null, true]);
  choose(UNUSED, select(UNUSED).value);
  expect([list(), button("Apply").disabled]).toEqual([null, true]);
  key("Enter");
  key("Enter");
  expect([list(), button("Apply").disabled]).toEqual([null, true]);
});
