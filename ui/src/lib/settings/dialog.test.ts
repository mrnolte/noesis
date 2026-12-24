import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { flushSync } from "svelte";
import { afterEach, expect, it } from "vitest";
import type { SettingChangeDto, SettingLayer, SettingSpecDto, SettingsPageDto, SettingsStateDto, SettingValueDto } from "../api/bindings";
import { foreign } from "../i18n/i18n.svelte";
import { uiSettings } from "../settings.svelte";
import { Workspace } from "../shell/workspace.svelte";
import { cleanUp, emitCore, mountTest, pressAt, uiSettingsOf, until } from "../../test/helpers";
import SettingsDialog from "./SettingsDialog.svelte";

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
const int = (value: number): SettingValueDto => ({ type: "Int", value });
const text = (value: string): SettingValueDto => ({ type: "Text", value });

/** An option with the messages of the core for `key`. */
function spec(key: string, kind: string, value: SettingValueDto, more: Partial<SettingSpecDto> = {}): SettingSpecDto {
  const id = `option-${key.replaceAll(/[._]/g, "-")}`;
  return { key, kind, range: null, unit: null, choices: [], default: value, title: { id: `${id}-title`, args: {} }, description: { id, args: {} }, warning: null, levels: ["User"], when: null, applies: "on-read", ...more };
}
const both: SettingLayer[] = ["User", "Project"];
const SPECS: SettingSpecDto[] = [
  spec("popups.tooltip", "millis", int(550), { range: [0, 5000], unit: { id: "setting-unit-millis", args: {} } }),
  spec("save.after_idle", "bool", bool(false)),
  spec("save.idle_seconds", "int", int(15), { range: [1, 3600], when: "save.after_idle" }),
  spec("cache.offline", "bool", bool(false), { applies: "restart" }),
  spec("cache.folder", "text", text("")),
  spec("write.read_back", "bool", bool(true), { levels: both, warning: { value: bool(false), message: { id: "option-write-read-back-warning", args: {} } } }),
  spec("write.missing_declarations", "choice", text("ask"), {
    levels: both,
    choices: ["ask", "add"].map((value) => ({ value, label: { id: `option-write-missing-declarations-value-${value}`, args: {} } })),
  }),
  spec("new_entities.namespace", "text", text(""), { levels: ["Project"] }),
];
const page = (id: string, group: string | null, options: string[]): SettingsPageDto => ({
  id,
  title: { id: `settings-page-${id}`, args: {} },
  group: group === null ? null : { id: `settings-group-${group}`, args: {} },
  sections: [{ title: null, options }],
});
const PAGES = [
  page("cache", null, ["cache.offline", "cache.folder"]),
  page("editor-general", "editor", ["popups.tooltip", "save.after_idle", "save.idle_seconds"]),
  page("new-entities", "ontologies", ["new_entities.namespace"]),
  page("formatting", "ontologies", ["write.read_back", "write.missing_declarations"]),
];

/** The settings files of a test, as the core reads and writes them. */
class Files {
  project: string | null = "/p";
  user: Record<string, SettingValueDto> = {};
  inProject: Record<string, SettingValueDto> = {};
  problems: { key: string; layer: SettingLayer }[] = [];
  lockedUser = false;
  /** What was asked to change, in order. */
  sent: { project: string | null; changes: SettingChangeDto[] }[] = [];
  /** The layer whose file cannot be written. */
  failing: SettingLayer | null = null;
  /** Holds the answers of the state back; each call releases the oldest one. */
  held: (() => void)[] | null = null;

  state(): SettingsStateDto {
    return {
      project: this.project,
      files: [
        { layer: "User", path: "/u/settings.toml", locked: this.lockedUser ? foreign("broken") : null },
        { layer: "Project", path: null, locked: this.project === null ? { id: "settings-without-project", args: {} } : null },
      ],
      options: SPECS.map(({ key, default: value }) => {
        const own = this.user[key];
        const project = this.project === null ? undefined : this.inProject[key];
        return {
          key,
          value: project ?? own ?? value,
          origin: project ? "Project" : own ? "User" : "Default",
          set: [...(own ? [{ layer: "User" as const, value: own }] : []), ...(project ? [{ layer: "Project" as const, value: project }] : [])],
          problems: this.problems.filter((p) => p.key === key).map(({ layer }) => ({ layer, message: foreign("does not fit") })),
        };
      }),
    };
  }

  change(changes: SettingChangeDto[]): string | null {
    for (const layer of ["User", "Project"] as const) {
      const own = changes.filter((change) => change.layer === layer);
      if (own.length === 0) continue;
      if (this.failing === layer) return "no access";
      const file = layer === "User" ? this.user : this.inProject;
      for (const { key, value } of own) {
        this.problems = this.problems.filter((p) => p.key !== key || p.layer !== layer);
        if (value === null) delete file[key];
        else file[key] = value;
      }
    }
    return null;
  }
}

/** The dialog open over a window with the project `/p`, unless `files` has none. */
async function opened(files = new Files()) {
  let closed = 0;
  mockIPC(
    (cmd, args) => {
      if (cmd === "settings_schema") return SPECS;
      if (cmd === "settings_pages") return PAGES;
      if (cmd === "settings_state") {
        const state = files.state();
        return files.held === null ? state : new Promise((resolve) => files.held?.push(() => resolve(state)));
      }
      if (cmd === "change_settings") {
        const sent = args as unknown as (typeof files.sent)[number];
        files.sent.push(structuredClone(sent));
        const failed = files.change(sent.changes);
        if (failed !== null) return Promise.reject({ diagnostics: [], code: "Other", message: foreign(failed), rejection: null, field: null, unsaved: null, path: null, declarations: null, disk: null });
      }
      return null;
    },
    { shouldMockEvents: true },
  );
  mockWindows("main");
  uiSettings.current ??= uiSettingsOf();
  const w = new Workspace();
  ws = w;
  if (files.project !== null) w.project = { revision: 1, root: files.project, documents: [], current: null, name: "p", has_settings: true };
  await w.listen();
  mountTest(SettingsDialog, { target: document.body, props: { ws: w, onclose: () => closed++ } });
  await until(() => document.querySelector("[data-page]") !== null);
  return { files, ws: w, closed: () => closed };
}

const row = (key: string) => document.querySelector<HTMLElement>(`[data-key="${key}"]`);
const input = (key: string) => row(key)!.querySelector("input")!;
const words = (element: Element | null) => (element?.textContent ?? "").replace(/\s+/g, " ").trim();
const pages = () => [...document.querySelectorAll<HTMLElement>("[data-page]")].map((e) => e.dataset.page);
const search = () => document.querySelector<HTMLInputElement>('input[placeholder]')!;

function button(name: string, within: ParentNode = document): HTMLButtonElement {
  const found = [...within.querySelectorAll("button")].find((b) => words(b) === name);
  if (!found) throw new Error(`no button ${name}`);
  return found;
}
function press(name: string, within: ParentNode = document) {
  button(name, within).click();
  flushSync();
}
function show(id: string) {
  document.querySelector<HTMLElement>(`[data-page="${id}"]`)!.click();
  flushSync();
}
function write(field: HTMLInputElement, value: string) {
  field.value = value;
  field.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
}
function toggle(key: string) {
  input(key).click();
  flushSync();
}

/** Waits until `count` changes were sent and nothing is left to save. */
const saved = (files: Files, count: number) => until(() => files.sent.length === count && !button("OK").disabled && button("Apply").disabled);

it("apply_sends_only_what_differs", async () => {
  const { files, closed } = await opened();
  expect(button("Apply").disabled).toBe(true);
  toggle("cache.offline");
  show("editor-general");
  write(input("popups.tooltip"), "700");
  // Back to what the file says: no change any more.
  toggle("save.after_idle");
  toggle("save.after_idle");
  show("cache");
  write(input("cache.folder"), "/c");
  write(input("cache.folder"), " ");
  press("Apply");
  await saved(files, 1);
  expect(files.sent).toEqual([
    {
      project: "/p",
      changes: [
        { layer: "User", key: "cache.offline", value: bool(true) },
        { layer: "User", key: "popups.tooltip", value: int(700) },
      ],
    },
  ]);
  expect(closed()).toBe(0);
  press("OK");
  await until(() => closed() === 1);
  expect(files.sent).toHaveLength(1);
});

it("cancel_changes_nothing", async () => {
  const { files, closed } = await opened();
  toggle("cache.offline");
  press("Cancel");
  expect(closed()).toBe(1);
  expect(files.sent).toEqual([]);
});

it("ok_stays_open_when_saving_fails", async () => {
  const { files, closed } = await opened();
  files.failing = "User";
  toggle("cache.offline");
  press("OK");
  await until(() => document.querySelector('[role="alert"]') !== null);
  expect(words(document.querySelector('[role="alert"]'))).toContain("no access");
  expect(closed()).toBe(0);
  expect(input("cache.offline").checked).toBe(true);
  files.failing = null;
  press("OK");
  await until(() => closed() === 1);
  expect(files.user["cache.offline"]).toEqual(bool(true));
});

it("what_was_written_leaves_the_draft", async () => {
  const { files } = await opened();
  files.failing = "Project";
  toggle("cache.offline");
  show("new-entities");
  write(input("new_entities.namespace"), "https://e.org/");
  press("Apply");
  await until(() => document.querySelector('[role="alert"]') !== null);
  // The user's file is written, the project's is not.
  files.failing = null;
  press("Apply");
  await saved(files, 2);
  expect(files.sent[1].changes).toEqual([{ layer: "Project", key: "new_entities.namespace", value: text("https://e.org/") }]);
  expect(document.querySelector('[role="alert"]')).toBeNull();
});

it("reset_removes_the_entry_of_the_chosen_layer", async () => {
  const files = new Files();
  files.user = { "write.read_back": bool(false) };
  files.inProject = { "write.read_back": bool(true) };
  await opened(files);
  show("formatting");
  const option = () => row("write.read_back")!;
  // The row begins on the layer the value comes from.
  expect(button("This Project", option()).getAttribute("aria-pressed")).toBe("true");
  press("For Me", option());
  expect(input("write.read_back").checked).toBe(false);
  expect(words(option())).toContain("The project uses: On");
  press("Reset", option());
  expect(input("write.read_back").checked).toBe(true);
  press("Apply");
  await saved(files, 1);
  expect(files.sent[0].changes).toEqual([{ layer: "User", key: "write.read_back", value: null }]);
  expect(files.inProject).toEqual({ "write.read_back": bool(true) });
});

it("a_value_of_the_layer_before_shows_until_the_project_has_its_own", async () => {
  const files = new Files();
  files.user = { "write.read_back": bool(false) };
  await opened(files);
  show("formatting");
  press("This Project", row("write.read_back")!);
  expect(input("write.read_back").checked).toBe(false);
  expect(words(row("write.read_back"))).toContain("From your settings");
  expect(words(row("write.read_back"))).toContain("are not checked for losses");
  toggle("write.read_back");
  expect(words(row("write.read_back"))).not.toContain("are not checked for losses");
  press("Apply");
  await saved(files, 1);
  expect(files.sent[0].changes).toEqual([{ layer: "Project", key: "write.read_back", value: bool(true) }]);
});

it("an_option_shows_once_the_one_it_depends_on_is_on", async () => {
  const { files } = await opened();
  show("editor-general");
  expect(row("save.idle_seconds")).toBeNull();
  toggle("save.after_idle");
  write(input("save.idle_seconds"), "0");
  expect(button("Apply").disabled).toBe(true);
  // What is wrong in a field that no longer shows keeps nothing from being saved.
  toggle("save.after_idle");
  expect(row("save.idle_seconds")).toBeNull();
  expect(button("OK").disabled).toBe(false);
  toggle("save.after_idle");
  write(input("save.idle_seconds"), "20");
  press("Apply");
  await until(() => files.sent.length === 1);
  expect(files.sent[0].changes.map(({ key }) => key).sort()).toEqual(["save.after_idle", "save.idle_seconds"]);
});

it("project_options_are_locked_without_a_project", async () => {
  const files = new Files();
  files.project = null;
  await opened(files);
  show("new-entities");
  expect(input("new_entities.namespace").disabled).toBe(true);
  expect(words(row("new_entities.namespace"))).toContain("no project is open");
  show("formatting");
  expect(input("write.read_back").disabled).toBe(false);
  expect(button("This Project", row("write.read_back")!).disabled).toBe(true);
});

it("a_file_that_cannot_be_changed_locks_its_options", async () => {
  const files = new Files();
  files.lockedUser = true;
  await opened(files);
  expect(input("cache.offline").disabled).toBe(true);
  expect(words(row("cache.offline"))).toContain("broken");
  show("new-entities");
  expect(input("new_entities.namespace").disabled).toBe(false);
});

it("an_option_that_needs_a_restart_says_so", async () => {
  await opened();
  expect(words(row("cache.offline"))).toContain("Counts once Noesis was restarted");
  expect(words(row("cache.folder"))).not.toContain("restarted");
});

it("a_number_outside_its_range_cannot_be_saved", async () => {
  await opened();
  show("editor-general");
  for (const wrong of ["", "5001", "-1", "1.5", "1e3", "abc"]) {
    write(input("popups.tooltip"), wrong);
    expect(input("popups.tooltip").value).toBe(wrong);
    expect(input("popups.tooltip").getAttribute("aria-invalid")).toBe("true");
    expect(words(row("popups.tooltip"))).toContain("A whole number from 0 to 5,000");
    expect([button("Apply").disabled, button("OK").disabled]).toEqual([true, true]);
  }
  // Said from another page, too.
  show("cache");
  expect(document.querySelector('[data-page="editor-general"] [aria-label="A value does not fit"]')).not.toBeNull();
  show("editor-general");
  write(input("popups.tooltip"), " 5000 ");
  expect(button("Apply").disabled).toBe(false);
});

it("an_invalid_value_in_a_file_shows_and_can_be_removed", async () => {
  const files = new Files();
  files.problems = [{ key: "cache.offline", layer: "User" }];
  await opened(files);
  expect(words(row("cache.offline"))).toContain("In your settings: does not fit");
  press("Reset", row("cache.offline")!);
  expect(words(row("cache.offline"))).not.toContain("does not fit");
  press("Apply");
  await saved(files, 1);
  expect(files.sent[0].changes).toEqual([{ layer: "User", key: "cache.offline", value: null }]);
});

it("a_change_elsewhere_updates_untouched_rows_and_marks_touched_ones", async () => {
  const { files } = await opened();
  write(input("cache.folder"), "/mine");
  files.user = { "cache.offline": bool(true), "cache.folder": text("/theirs") };
  await emitCore("SettingsChanged", { keys: ["cache.offline"], layers: ["cache.offline", "cache.folder"] });
  await until(() => input("cache.offline").checked);
  expect(input("cache.folder").value).toBe("/mine");
  expect(words(row("cache.folder"))).toContain("Changed elsewhere: /theirs");
  expect(words(row("cache.offline"))).not.toContain("Changed elsewhere");
  press("Take Over", row("cache.folder")!);
  expect(input("cache.folder").value).toBe("/theirs");
  expect(button("Apply").disabled).toBe(true);
});

it("an_old_answer_does_not_replace_a_newer_one", async () => {
  const { files } = await opened();
  files.held = [];
  files.user = { "cache.folder": text("/old") };
  await emitCore("SettingsChanged", { keys: ["cache.folder"], layers: ["cache.folder"] });
  await until(() => files.held?.length === 1);
  files.user = { "cache.folder": text("/new") };
  await emitCore("SettingsChanged", { keys: ["cache.folder"], layers: ["cache.folder"] });
  await until(() => files.held?.length === 2);
  const [first, second] = files.held;
  second();
  await until(() => input("cache.folder").value === "/new");
  first();
  await new Promise((resolve) => setTimeout(resolve, 20));
  flushSync();
  expect(input("cache.folder").value).toBe("/new");
});

it("a_project_change_drops_drafts_of_the_project", async () => {
  const { files, ws: w } = await opened();
  toggle("cache.offline");
  show("new-entities");
  write(input("new_entities.namespace"), "https://e.org/");
  files.project = "/other";
  w.project = { ...w.project!, root: "/other" };
  await until(() => input("new_entities.namespace").value === "");
  press("Apply");
  await until(() => files.sent.length === 1);
  expect(files.sent).toEqual([{ project: "/other", changes: [{ layer: "User", key: "cache.offline", value: bool(true) }] }]);
});

it("search_finds_titles_descriptions_and_keys_in_the_language_shown", async () => {
  await opened();
  const found = (query: string) => {
    write(search(), query);
    return { pages: pages(), rows: [...document.querySelectorAll<HTMLElement>("[data-key]")].map((e) => e.dataset.key) };
  };
  expect(found("tooltips")).toEqual({ pages: ["editor-general"], rows: ["popups.tooltip"] });
  expect(words(document.querySelector("mark"))).toBe("Tooltips");
  expect(words(document.querySelector('[role="status"]'))).toBe("1 Setting Found");
  // A description, a name of a value, a page, a key.
  expect(found("absolute path").rows).toEqual(["cache.folder"]);
  expect(found("without asking").rows).toEqual(["write.missing_declarations"]);
  expect(found("new entities").pages).toEqual(["new-entities"]);
  expect(found("write.read_back").rows).toEqual(["write.read_back"]);
  expect(words(row("write.read_back"))).toContain("write.read_back");
  expect(found("ordner")).toEqual({ pages: [], rows: [] });
  expect(words(document.querySelector('[role="dialog"]'))).toContain("No Setting Matches the Search");
  uiSettings.current = uiSettingsOf({ language: "German" });
  flushSync();
  expect(found("ordner").rows).toEqual(["cache.folder"]);
});

it("the_dialog_works_with_the_keyboard_alone", async () => {
  const { files, closed } = await opened();
  expect(document.activeElement).toBe(search());
  // The pages are one stop of Tab; the arrows, Home and End choose.
  const stops = () => [...document.querySelectorAll<HTMLElement>("[data-page]")].filter((e) => e.tabIndex === 0).map((e) => e.dataset.page);
  const current = () => document.querySelector<HTMLElement>('[aria-current="page"]')!;
  expect(stops()).toEqual(["cache"]);
  current().focus();
  for (const [key, page] of [["ArrowDown", "editor-general"], ["End", "formatting"], ["ArrowDown", "formatting"], ["ArrowUp", "new-entities"], ["Home", "cache"]]) {
    pressAt(document.activeElement, { key });
    flushSync();
    expect(current().dataset.page).toBe(page);
    expect(document.activeElement).toBe(current());
    expect(stops()).toEqual([page]);
  }
  // Enter in the search goes to the first hit, in a field it is OK.
  search().focus();
  write(search(), "folder");
  pressAt(search(), { key: "Enter" });
  await until(() => document.activeElement === input("cache.folder"));
  expect(closed()).toBe(0);
  write(input("cache.folder"), "/c");
  pressAt(input("cache.folder"), { key: "Enter" });
  await until(() => closed() === 1);
  expect(files.user).toEqual({ "cache.folder": text("/c") });
});

it("the_focus_stays_in_the_dialog_when_its_button_goes", async () => {
  const files = new Files();
  files.user = { "cache.offline": bool(true), "cache.folder": text("/c") };
  const { closed } = await opened(files);
  const click = (name: string, within: ParentNode = document) => {
    button(name, within).focus();
    press(name, within);
  };
  click("Reset", row("cache.offline")!);
  await until(() => document.activeElement === input("cache.offline"));
  write(input("cache.folder"), "/mine");
  files.user["cache.folder"] = text("/theirs");
  await emitCore("SettingsChanged", { keys: ["cache.folder"], layers: ["cache.folder"] });
  await until(() => words(row("cache.folder")).includes("Changed elsewhere"));
  click("Take Over", row("cache.folder")!);
  await until(() => document.activeElement === input("cache.folder"));
  click("Apply");
  await saved(files, 1);
  await until(() => document.activeElement === button("OK"));
  pressAt(document.activeElement, { key: "Escape" });
  expect(closed()).toBe(1);
});

it("escape_clears_the_search_before_it_closes", async () => {
  const { closed } = await opened();
  write(search(), "folder");
  pressAt(input("cache.folder"), { key: "Escape" });
  flushSync();
  expect(search().value).toBe("");
  expect(closed()).toBe(0);
  pressAt(search(), { key: "Escape", isComposing: true });
  expect(closed()).toBe(0);
  pressAt(search(), { key: "Escape" });
  expect(closed()).toBe(1);
});

it("the_backdrop_does_not_discard_changes", async () => {
  const { closed } = await opened();
  const backdrop = document.querySelector<HTMLElement>(".dim")!;
  toggle("cache.offline");
  backdrop.click();
  expect(closed()).toBe(0);
  toggle("cache.offline");
  backdrop.click();
  expect(closed()).toBe(1);
});

it("every_control_has_its_title_and_what_is_said_about_it", async () => {
  await opened();
  for (const id of pages()) {
    show(id!);
    for (const control of document.querySelectorAll<HTMLElement>("[data-key] :is(input, select)")) {
      const group = control.closest('[role="radiogroup"]');
      const named = group ?? control;
      const title = group ? document.getElementById(group.getAttribute("aria-labelledby")!) : (control as HTMLInputElement).labels?.[0];
      expect(words(title ?? null)).not.toBe("");
      expect(words(document.getElementById(named.getAttribute("aria-describedby")!))).not.toBe("");
    }
  }
});

it("the_page_is_the_last_one_when_the_dialog_opens_again", async () => {
  const { ws: w } = await opened();
  show("formatting");
  expect(w.settingsPage).toBe("formatting");
});
