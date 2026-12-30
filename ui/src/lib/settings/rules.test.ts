// Rules, groups and suppressions in the settings dialog, with the options, pages and rules of the core.

import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { flushSync } from "svelte";
import { afterEach, expect, it } from "vitest";
import type { SettingChangeDto, SettingEntryDto, SettingLayer, SettingsStateDto, SettingValueDto, SuppressionDto } from "../api/bindings";
import { app } from "../actions/platform.svelte";
import { foreign, msg } from "../i18n/i18n.svelte";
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
      project: "/p",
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
  mockWindows("main");
  uiSettings.current ??= uiSettingsOf();
  const w = new Workspace();
  ws = w;
  w.project = { revision: 1, root: "/p", documents: [], current: null, name: "p", has_settings: true };
  prepare(w);
  await w.listen();
  mountTest(SettingsDialog, { target: document.body, props: { ws: w, onclose: () => {} } });
  await until(() => document.querySelector(`[data-rule="${UNUSED}"]`) !== null && !document.querySelector("[inert]"));
  return { files, ws: w };
}

const words = (element: Element | null) => (element?.textContent ?? "").replace(/\s+/g, " ").trim();
const row = (name: string) => document.querySelector<HTMLElement>(`[data-entry="${name}"]`);
const select = (rule: string) => row(rule)!.querySelector("select")!;
/** The words of what a rule is set to. */
const shown = (rule: string) => words(select(rule).selectedOptions[0]);
const box = (group: string) => row(group)!.querySelector<HTMLInputElement>("input")!;
const said = (name: string) => words(row(name));

function choose(rule: string, value: string) {
  select(rule).value = value;
  select(rule).dispatchEvent(new Event("change", { bubbles: true }));
  flushSync();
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
  expect(select(UNUSED).selectedOptions[0].textContent).toBe("Warning (Default)");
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
  const row = () => document.querySelector<HTMLElement>(`[data-key="${EMPTY}"]`)!;
  const tick = () => row().querySelector<HTMLInputElement>("input")!;
  expect(words(row())).not.toContain("does not use personal rule settings");
  click(document.querySelector<HTMLElement>('[data-key="diagnostics.user_rules"] input')!);
  expect(words(row())).toContain("This project does not use personal rule settings");
  press("This Project", row());
  expect(tick().checked).toBe(false);
  expect(words(row())).not.toContain("From your settings");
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
  const link = document.querySelector<HTMLElement>(`[data-rule="${UNUSED}"] [role=link]`)!;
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
    return [...document.querySelectorAll<HTMLElement>("[data-rule]")].map((e) => e.dataset.rule);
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
