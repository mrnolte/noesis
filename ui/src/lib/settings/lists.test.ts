// Lists and tables in the settings dialog, with the options and pages of the core.

import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { flushSync } from "svelte";
import { afterEach, expect, it } from "vitest";
import type { NameSourceDto, SettingChangeDto, SettingFaultDto, SettingLayer, SettingSpecDto, SettingsPageDto, SettingsStateDto, SettingValueDto } from "../api/bindings";
import { foreign } from "../i18n/i18n.svelte";
import { uiSettings } from "../settings.svelte";
import { Workspace } from "../shell/workspace.svelte";
import * as core from "../../test/settings";
import { cleanUp, emitCore, mountTest, pressAt, uiSettingsOf, until } from "../../test/helpers";
import SettingsDialog from "./SettingsDialog.svelte";

const LANGUAGES = "project.languages";
const NAMES = "rendering.names";
const NAMESPACES = "new_entities.namespaces";

let ws: Workspace | null = null;
afterEach(() =>
  cleanUp({
    afterUnmount: () => {
      ws?.stop();
      ws = null;
    },
  }),
);

const list = (...value: string[]): SettingValueDto => ({ type: "List", value });
const map = (...value: [string, string][]): SettingValueDto => ({ type: "Map", value });
const names = (...value: NameSourceDto[]): SettingValueDto => ({ type: "Names", value });
const label = (tag: string): NameSourceDto => ({ type: "Label", value: { type: "Tag", value: tag } });

/** The project file and what the core says of values to be set. */
class Project {
  specs: SettingSpecDto[] = core.SCHEMA;
  pages: SettingsPageDto[] = core.PAGES;
  values: Record<string, SettingValueDto> = {};
  problems: { key: string; index: number | null }[] = [];
  sent: SettingChangeDto[] = [];
  /** The places of the entries that do not fit, by what the core is asked about. */
  check: (value: SettingValueDto) => number[] = () => [];
  /** Holds the answers about values back; a call releases it. */
  held: (() => void)[] | null = null;

  state(): SettingsStateDto {
    const at = (layer: SettingLayer) => ({ layer, path: "/s.toml", locked: null });
    return {
      project: "/p",
      files: [at("User"), at("Project")],
      options: this.specs.map(({ key, default: value }) => {
        const own = this.values[key];
        return {
          key,
          value: own ?? value,
          origin: own ? "Project" : "Default",
          set: own ? [{ layer: "Project", value: own }] : [],
          problems: this.problems.filter((p) => p.key === key).map(({ index }) => ({ layer: "Project", index, message: foreign("does not fit") })),
        };
      }),
    };
  }
}

/** The dialog open on `page` over the project of `files`. */
async function opened(page: string, files = new Project()) {
  mockIPC(
    (cmd, args) => {
      if (cmd === "settings_schema") return files.specs;
      if (cmd === "settings_pages") return files.pages;
      if (cmd === "settings_state") return structuredClone(files.state());
      if (cmd === "check_setting") {
        const faults: SettingFaultDto[] = files.check((args as { value: SettingValueDto }).value).map((index) => ({ index, message: foreign("no such thing") }));
        return files.held === null ? faults : new Promise((resolve) => files.held?.push(() => resolve(faults)));
      }
      if (cmd === "change_settings") {
        const { changes } = structuredClone(args) as unknown as { changes: SettingChangeDto[] };
        files.sent.push(...changes);
        for (const { key, value } of changes) {
          files.problems = files.problems.filter((p) => p.key !== key);
          if (value === null) delete files.values[key];
          else files.values[key] = value;
        }
      }
      return null;
    },
    { shouldMockEvents: true },
  );
  mockWindows("main");
  uiSettings.current ??= uiSettingsOf();
  ws = new Workspace();
  const doc = (key: string, origin: "Project" | "External") => ({ id: 0, path: { path: key, shown: key }, key, origin: { type: origin }, name: "", format: "Turtle" });
  ws.project = { revision: 1, root: "/p", documents: [doc("sub/b.ttl", "Project"), doc("a.ttl", "Project"), doc("/x/far.ttl", "External")], current: null, name: "p", has_settings: true } as unknown as Workspace["project"];
  ws.settingsPage = page;
  await ws.listen();
  mountTest(SettingsDialog, { target: document.body, props: { ws, onclose: () => {} } });
  await until(() => document.querySelector("[data-key]") !== null);
  return files;
}

const words = (element: Element | null | undefined) => (element?.textContent ?? "").replace(/\s+/g, " ").trim();
const row = (key: string) => document.querySelector<HTMLElement>(`[data-key="${key}"]`)!;
const entries = (key: string) => [...row(key).querySelectorAll<HTMLElement>("li")];
const fields = (key: string) => [...row(key).querySelectorAll<HTMLInputElement>("li input")];
const texts = (key: string) => fields(key).map((field) => field.value);
const said = (key: string) => words(row(key).querySelector('[role="status"]'));

function button(name: string, within: ParentNode = document): HTMLButtonElement {
  const found = [...within.querySelectorAll("button")].find((b) => (b.getAttribute("aria-label") ?? words(b)) === name);
  if (!found) throw new Error(`no button ${name}`);
  return found;
}
async function press(name: string, within: ParentNode = document) {
  const pressed = button(name, within);
  pressed.focus();
  pressed.click();
  flushSync();
  await new Promise((resolve) => setTimeout(resolve));
}
function write(field: HTMLInputElement, value: string) {
  field.value = value;
  field.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
}
function choose(field: HTMLSelectElement, value: string) {
  field.value = value;
  field.dispatchEvent(new Event("change", { bubbles: true }));
  flushSync();
}
const selects = (key: string, at: number) => [...entries(key)[at].querySelectorAll("select")];
async function apply(files: Project, count: number) {
  await press("Apply");
  await until(() => files.sent.length === count && button("Apply").disabled);
}

it("entries_are_added_changed_moved_and_removed", async () => {
  const files = new Project();
  files.values[LANGUAGES] = list("de", "en");
  await opened("languages", files);
  expect(texts(LANGUAGES)).toEqual(["de", "en"]);
  expect(words(entries(LANGUAGES)[0])).toContain("German");
  await press("Add", row(LANGUAGES));
  expect(document.activeElement).toBe(fields(LANGUAGES)[2]);
  write(fields(LANGUAGES)[2], " x-𝔘 ");
  expect(texts(LANGUAGES)[2]).toBe(" x-𝔘 ");
  await press("Move Up: x-𝔘");
  expect(texts(LANGUAGES)).toEqual(["de", " x-𝔘 ", "en"]);
  expect(said(LANGUAGES)).toBe("x-𝔘 is now 2 of 3");
  expect(document.activeElement).toBe(button("Move Up: x-𝔘"));
  // At an end, its button is off and the other one takes the focus.
  await press("Move Up: x-𝔘");
  expect(document.activeElement).toBe(button("Move Down: x-𝔘"));
  await press("Remove: de");
  expect(texts(LANGUAGES)).toEqual([" x-𝔘 ", "en"]);
  expect(document.activeElement).toBe(fields(LANGUAGES)[1]);
  await apply(files, 1);
  expect(files.sent).toEqual([{ layer: "Project", key: LANGUAGES, value: list("x-𝔘", "en") }]);
});

it("alt_and_the_arrows_move_an_entry_and_keep_the_focus", async () => {
  const files = new Project();
  files.values[LANGUAGES] = list("de", "en", "de");
  await opened("languages", files);
  const field = fields(LANGUAGES)[2];
  field.focus();
  // Alone, an arrow stays with the field.
  expect(pressAt(field, { key: "ArrowUp" }).defaultPrevented).toBe(false);
  for (const place of [1, 0]) {
    expect(pressAt(field, { key: "ArrowUp", altKey: true }).defaultPrevented).toBe(true);
    await until(() => fields(LANGUAGES)[place] === field);
    await until(() => document.activeElement === field);
  }
  pressAt(field, { key: "ArrowUp", altKey: true });
  await new Promise((resolve) => setTimeout(resolve));
  expect(fields(LANGUAGES)[0]).toBe(field);
  await apply(files, 1);
  expect(files.sent[0].value).toEqual(list("de", "de", "en"));
  // Back to what the file says: nothing to save.
  pressAt(field, { key: "ArrowDown", altKey: true });
  await until(() => !button("Apply").disabled || fields(LANGUAGES)[1] === field);
  expect(texts(LANGUAGES)).toEqual(["de", "de", "en"]);
  expect(button("Apply").disabled).toBe(true);
});

it("an_emptied_list_is_saved_as_empty_and_reset_removes_it", async () => {
  const files = new Project();
  files.values[NAMES] = names({ type: "Iri" });
  files.values[NAMESPACES] = map(["a.ttl", "http://e/a#"]);
  await opened("rendering", files);
  await press("Remove: Whole IRI");
  expect(words(row(NAMES))).toContain("No Entries");
  expect(document.activeElement).toBe(button("Add", row(NAMES)));
  await apply(files, 1);
  expect(files.sent[0]).toEqual({ layer: "Project", key: NAMES, value: names() });
  await press("Reset Sources of Names");
  // The sources of the layer before show again.
  expect(entries(NAMES)).toHaveLength(10);
  await apply(files, 2);
  expect(files.sent[1].value).toBeNull();
  // A table without entries says nothing, so it is no entry of the file.
  document.querySelector<HTMLElement>('[data-page="new-entities"]')!.click();
  flushSync();
  await press("Remove: a.ttl");
  await apply(files, 3);
  expect(files.sent[2].value).toBeNull();
});

it("an_empty_row_is_no_entry", async () => {
  const files = await opened("languages");
  await press("Add", row(LANGUAGES));
  expect(fields(LANGUAGES)).toHaveLength(1);
  expect(button("Apply").disabled).toBe(true);
  write(fields(LANGUAGES)[0], "de");
  await press("Add", row(LANGUAGES));
  await press("Add", row(LANGUAGES));
  write(fields(LANGUAGES)[2], "en");
  await apply(files, 1);
  expect(files.sent[0].value).toEqual(list("de", "en"));
});

it("an_entry_that_does_not_fit_says_so_in_its_row_and_blocks_saving", async () => {
  const files = new Project();
  files.values[LANGUAGES] = list("de", "d");
  files.problems = [{ key: LANGUAGES, index: 1 }];
  files.check = (value) => (value as { value: string[] }).value.flatMap((tag, at) => (tag.length === 1 ? [at] : []));
  await opened("languages", files);
  // What the file holds blocks nothing.
  expect(words(entries(LANGUAGES)[1])).toContain("does not fit");
  expect(words(row(LANGUAGES))).not.toContain("In the project: does not fit");
  expect(button("OK").disabled).toBe(false);
  // A row without an entry before it does not count.
  await press("Add", row(LANGUAGES));
  await press("Add", row(LANGUAGES));
  write(fields(LANGUAGES)[1], "en");
  write(fields(LANGUAGES)[3], "x");
  await until(() => words(entries(LANGUAGES)[3]).includes("no such thing"));
  expect(words(entries(LANGUAGES)[1])).not.toContain("no such thing");
  expect(fields(LANGUAGES)[3].getAttribute("aria-invalid")).toBe("true");
  const about = fields(LANGUAGES)[3].getAttribute("aria-describedby")!.split(" ")[0];
  expect(words(document.getElementById(about))).toBe("no such thing");
  expect(button("OK").disabled).toBe(true);
  expect(document.querySelector('[data-page="languages"] [role="img"]')).not.toBeNull();
  write(fields(LANGUAGES)[3], "xy");
  await until(() => !button("OK").disabled);
});

it("an_old_check_does_not_count_for_a_newer_list", async () => {
  const files = new Project();
  files.check = (value) => ((value as { value: string[] }).value[0] === "d" ? [0] : []);
  files.held = [];
  await opened("languages", files);
  await press("Add", row(LANGUAGES));
  write(fields(LANGUAGES)[0], "d");
  write(fields(LANGUAGES)[0], "de");
  await until(() => files.held?.length === 2);
  const [first, second] = files.held;
  second();
  first();
  await new Promise((resolve) => setTimeout(resolve, 20));
  expect(words(entries(LANGUAGES)[0])).not.toContain("no such thing");
  expect(button("OK").disabled).toBe(false);
});

it("a_list_changed_elsewhere_shows_and_a_touched_one_is_marked", async () => {
  const files = new Project();
  files.values[LANGUAGES] = list("de");
  await opened("languages", files);
  const changed = () => emitCore("SettingsChanged", { keys: [LANGUAGES], layers: [LANGUAGES] });
  files.values[LANGUAGES] = list("en", "fr");
  await changed();
  await until(() => texts(LANGUAGES).join() === "en,fr");
  write(fields(LANGUAGES)[0], "it");
  files.values[LANGUAGES] = list("es");
  await changed();
  await until(() => words(row(LANGUAGES)).includes("Changed elsewhere: es"));
  expect(texts(LANGUAGES)).toEqual(["it", "fr"]);
  await press("Use That Value");
  expect(texts(LANGUAGES)).toEqual(["es"]);
});

it("name_sources_are_chosen_by_source_and_language", async () => {
  const files = new Project();
  files.values[NAMES] = names({ type: "Fragment" });
  await opened("rendering", files);
  expect(selects(NAMES, 0)).toHaveLength(1);
  choose(selects(NAMES, 0)[0], "Property");
  const iri = fields(NAMES)[0];
  write(iri, " http://e/p ");
  choose(selects(NAMES, 0)[1], "Tag");
  write(fields(NAMES)[1], "de");
  expect(words(entries(NAMES)[0])).toContain("German");
  // Another property keeps the language.
  await press("Add", row(NAMES));
  choose(selects(NAMES, 1)[0], "PrefLabel");
  choose(selects(NAMES, 1)[1], "Any");
  await apply(files, 1);
  expect(files.sent[0].value).toEqual(
    names({ type: "Property", value: { iri: "http://e/p", lang: { type: "Tag", value: "de" } } }, { type: "PrefLabel", value: { type: "Any" } }),
  );
  choose(selects(NAMES, 0)[0], "Label");
  await apply(files, 2);
  expect(files.sent[1].value).toEqual(names(label("de"), { type: "PrefLabel", value: { type: "Any" } }));
});

it("an_entry_no_source_reads_stays_until_it_is_replaced", async () => {
  const files = new Project();
  files.values[NAMES] = names({ type: "Unread", value: "lable" }, { type: "Iri" });
  files.problems = [{ key: NAMES, index: 0 }];
  files.check = (value) => (value as { value: NameSourceDto[] }).value.flatMap((source, at) => (source.type === "Unread" ? [at] : []));
  await opened("rendering", files);
  const chosen = () => selects(NAMES, 0)[0].selectedOptions[0].textContent;
  expect(chosen()).toBe("lable");
  await press("Add", row(NAMES));
  // The rest cannot be saved with it.
  await until(() => button("OK").disabled);
  expect(chosen()).toBe("lable");
  choose(selects(NAMES, 0)[0], "Prefixed");
  expect([...selects(NAMES, 0)[0].options].map((option) => option.value)).not.toContain("Unread");
  await until(() => !button("OK").disabled);
});

it("namespaces_offer_the_ontologies_of_the_project", async () => {
  const files = await opened("new-entities");
  await press("Add", row(NAMESPACES));
  const [name, namespace] = fields(NAMESPACES);
  expect([...name.list!.options].map((option) => option.value)).toEqual(["a.ttl", "b.ttl"]);
  write(name, "b.ttl");
  write(namespace, "http://e/b#");
  await apply(files, 1);
  expect(files.sent[0].value).toEqual(map(["b.ttl", "http://e/b#"]));
});

it("lists_of_files_take_paths", async () => {
  const files = new Project();
  const paths = ["project.exclude", "project.locked", "diagnostics.exclude"];
  files.pages = [{ id: "project", title: foreign("Project"), group: null, sections: [{ title: null, options: paths }] }];
  files.values["project.exclude"] = list("old/𝔘.ttl");
  await opened("project", files);
  for (const key of paths) {
    await press("Add", row(key));
    write(fields(key).at(-1)!, "sub/folder");
  }
  await apply(files, 3);
  expect(files.sent.map(({ key, value }) => [key, value])).toEqual([
    ["project.exclude", list("old/𝔘.ttl", "sub/folder")],
    ["project.locked", list("sub/folder")],
    ["diagnostics.exclude", list("sub/folder")],
  ]);
});
