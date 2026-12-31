// Every list that can be filtered shows where the text is in its rows. The table names them all: a filter field in a
// component that is not in it fails.

import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { flushSync, type Component } from "svelte";
import { afterEach, expect, it } from "vitest";
import ShortcutsDialog from "../actions/ShortcutsDialog.svelte";
import type { EntityNode } from "../api/bindings";
import { foreign, msg } from "../i18n/i18n.svelte";
import SettingsDialog from "../settings/SettingsDialog.svelte";
import PickPopup from "../shell/PickPopup.svelte";
import { Workspace } from "../shell/workspace.svelte";
import { CATALOG, PAGES, SCHEMA } from "../../test/settings";
import { cleanUp, mountTest, pressAt, until, windowKeys } from "../../test/helpers";
import Welcome from "../../welcome/Welcome.svelte";
import EntitiesTool from "./EntitiesTool.svelte";
import LanguageTool from "./LanguageTool.svelte";
import { ToolLayout } from "./layout.svelte";
import ProblemsTool from "./ProblemsTool.svelte";
import ProjectTool from "./ProjectTool.svelte";

let ws: Workspace | null = null;
afterEach(() =>
  cleanUp({
    afterUnmount: () => {
      ws?.stop();
      ws = null;
    },
  }),
);

const LOCATION = { file: "/p/a.ttl", line: 5, column: 1, range: null, doc: 3, axiom: { doc: 3, key: 7 }, anchor: null, view: null };
const ENTITY: EntityNode = { iri: "http://e/Machine", name: "Machine", shown: { text: "Machine", source: msg("name-from-fragment"), ambiguous: null }, kind: "Class", imported: false, origin: "Current", children: 0 };
const FILE = { name: "machines.ttl", path: "ontologies/machines.ttl", kind: "Ontology", doc: 3, editable: true, current: true, has_children: false, new_file_folder: "ontologies" };

function core(cmd: string): unknown {
  switch (cmd) {
    case "entity_kinds":
      return { revision: 1, kinds: [{ kind: "Class", count: 1 }] };
    case "entity_filter":
      return { revision: 1, total: 1, nodes: [ENTITY] };
    case "project_files":
      return { revision: 1, folder: "", entries: [FILE] };
    case "project_files_filter":
      return { total: 1, entries: [FILE] };
    case "problem_summary":
      return { revision: 4, stand: 1, partial: false, groups: [{ key: { type: "File", path: "/p/a.ttl", doc: 3 }, title: "a.ttl", counts: { error: 1, warning: 0, weak_warning: 0, info: 0 } }] };
    case "problem_page":
      return { revision: 4, stand: 1, total: 1, items: [{ id: "d1", rule: "r", severity: "Error", locations: [LOCATION], message: foreign("A machine without a name"), detail: null, related: [], fixes: [], suppressible: true }] };
    case "language_details":
      return { revision: 4, pending: false, doc: 3, side: "Ontology", expressivity: "AL", target_unavailable: null, targets: [], filtered: false, groups: [{ key: { type: "Profile", profile: "EL" }, title: foreign("EL"), detail: null, met: false, count: 1, total: 1 }] };
    case "language_page":
      return { revision: 4, pending: false, total: 1, items: [{ message: foreign("A machine with an inverse"), row: null, location: LOCATION, category: null }] };
    case "recent_projects":
      return [{ path: "/p/machines", name: "Machine Shop", folder: true, opened_ms: 0, missing: false }];
    case "settings_schema":
      return SCHEMA;
    case "settings_pages":
      return PAGES;
    case "rule_catalog":
      return CATALOG;
    case "suppressions":
      return [];
    case "settings_state":
      return { project: "/p", files: [], options: SCHEMA.map(({ key, default: value }) => ({ key, value, origin: "Default", set: [], entries: [], problems: [] })) };
    default:
      return null;
  }
}

interface List {
  /** The component with the field. */
  name: string;
  open: (ws: Workspace) => HTMLInputElement | Promise<HTMLInputElement>;
  text: string;
  /** What is marked in the rows, once each. */
  marked: string[];
}

const field = (label: string) => document.querySelector<HTMLInputElement>(`input[aria-label="${label}"]`);

/** A tool window, with its filter opened by its key. */
const inTool = (name: string, component: Component<{ ws: Workspace; layout: ToolLayout }>, marked: string[]): List => ({
  name,
  open: async (space) => {
    mountTest(component, { target: document.body, props: { ws: space, layout: new ToolLayout() } });
    windowKeys(space);
    await until(() => document.querySelector('[role="treeitem"]') !== null);
    document.querySelector<HTMLElement>('[role="tree"]')?.focus();
    pressAt(document.activeElement, { key: "f", ctrlKey: true });
    await until(() => document.querySelector(".pane input") !== null);
    return document.querySelector<HTMLInputElement>(".pane input")!;
  },
  text: "machi",
  marked,
});

const settings = (page: string) => async (space: Workspace) => {
  space.settingsPage = page;
  mountTest(SettingsDialog, { target: document.body, props: { ws: space, onclose: () => {} } });
  await until(() => document.querySelector("[data-key]") !== null);
};

const LISTS: List[] = [
  inTool("EntitiesTool", EntitiesTool, ["Machi"]),
  inTool("ProjectTool", ProjectTool, ["machi"]),
  inTool("ProblemsTool", ProblemsTool, ["machi"]),
  inTool("LanguageTool", LanguageTool, ["machi"]),
  {
    name: "PickPopup",
    open: () => {
      const targets = ["machines", "other"].map((name, id) => ({ id, name, tag: "t" }));
      mountTest(PickPopup, { target: document.body, props: { heading: "h", targets, extra: [], anchor: document.body, onpick: () => {}, onclose: () => {} } });
      return field("Filter Ontologies")!;
    },
    text: "machi",
    marked: ["machi"],
  },
  {
    name: "Welcome",
    open: async () => {
      mountTest(Welcome, { target: document.body, props: {} });
      await until(() => document.querySelector(".wrow") !== null);
      return document.querySelector<HTMLInputElement>(".wsearch input")!;
    },
    text: "machi",
    // In the name and in the path.
    marked: ["Machi", "machi"],
  },
  {
    name: "ShortcutsDialog",
    open: () => {
      mountTest(ShortcutsDialog, { target: document.body, props: { onclose: () => {} } });
      return document.querySelector<HTMLInputElement>("input")!;
    },
    text: "ctrl+shift+f",
    marked: ["Ctrl+Shift+F"],
  },
  {
    name: "SettingsDialog",
    open: async (space) => {
      await settings("cache")(space);
      return field("Search Settings")!;
    },
    text: "cache",
    marked: ["Cache", "cache"],
  },
  {
    name: "RulesTree",
    open: async (space) => {
      await settings("inspections")(space);
      await until(() => document.querySelector(".side .filter input") !== null);
      return document.querySelector<HTMLInputElement>(".side .filter input")!;
    },
    text: "unused prefix",
    marked: ["Unused prefix"],
  },
];

for (const { name, open, text, marked } of LISTS) {
  it(`every_filtered_list_highlights_its_hits: ${name}`, async () => {
    mockIPC((cmd) => core(cmd), { shouldMockEvents: true });
    mockWindows("main");
    ws = new Workspace();
    ws.project = { revision: 4, root: "/p", documents: [], current: 3, name: "p", has_settings: true };
    ws.current = 3;
    ws.languageUi = { ...ws.languageUi, doc: 3, tab: "EL" };
    const input = await open(ws);
    flushSync();
    expect(document.querySelector("mark")).toBeNull();
    input.value = text;
    input.dispatchEvent(new Event("input", { bubbles: true }));
    const found = () => [...new Set([...document.querySelectorAll("mark")].map((mark) => mark.textContent))].sort();
    await until(() => found().length > 0);
    expect(found()).toEqual([...marked].sort());
  });
}

it("every_field_that_filters_a_list_is_one_of_these", () => {
  const sources = join(import.meta.dirname, "..", "..");
  const files = readdirSync(sources, { recursive: true, encoding: "utf8" }).filter((file) => file.endsWith(".svelte"));
  const filtering = files.flatMap((file) => {
    const text = readFileSync(join(sources, file), "utf8");
    const fields = [...text.matchAll(/<input[^>]*?(?:placeholder|aria-label)=\{t\("[\w-]*(?:filter|search)[\w-]*"/gs)].length > 0;
    const name = file.replaceAll("\\", "/").split("/").pop()!.replace(".svelte", "");
    // The tool windows have the field of `ToolWindow`, which they ask for.
    return (fields && name !== "ToolWindow") || /<ToolWindow[^>]*?\sfilterable\s/s.test(text) ? [name] : [];
  });
  expect(filtering.sort()).toEqual(LISTS.map(({ name }) => name).sort());
});
