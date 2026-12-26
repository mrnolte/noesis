// The table of every action and the places it is offered at, written from the registry into `places.md`. With
// `NOESIS_WRITE_PLACES` set (`just places`) the test writes it, else it compares it with the file. That the menus open
// as the table says is tried in the windows (`src/keyboard.scene.ts`) and in the app
// (`e2e/flows/every-menu.test.ts`). Not in it: buttons that are no action, and dragging.

import { readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { beforeEach, expect, test } from "vitest";
import { worded } from "../i18n/i18n.svelte";
import { type AnyAction, nameOf, shortcutOf } from "./action";
import { DRAFT_MENU } from "./draft";
import { layoutActions, type MenuLayout } from "./menus";
import { app } from "./platform.svelte";
import { PROBLEM_MENU } from "./problem";
import { ALL_ACTIONS, MAIN_MENU, newMenu, NEW_ITEMS, PROJECT_SWITCHER } from "./registry";
import { VIEW_MENUS } from "./row";
import { FOCUS_MENU, TAB_MENU } from "./tab";
import { ENTITY_MENU, FILE_MENU, KIND_MENU, NEW_FILE_MENU, TOOL_MENU } from "./tree";

const FILE = resolve("src/lib/actions/places.md");

interface Place {
  name: string;
  actions: readonly AnyAction[];
  /** Whether the menu opens with the keyboard. */
  keyboard: boolean;
}

const place = (name: string, layout: MenuLayout<never>, keyboard = true): Place => ({ name, actions: layoutActions(layout) as AnyAction[], keyboard });
const view = (kind: keyof typeof VIEW_MENUS, name: string, keyboard = true) => place(name, VIEW_MENUS[kind] as MenuLayout<never>, keyboard);

const PLACES: readonly Place[] = [
  ...MAIN_MENU.map(({ label, items }) => place(`Main Menu › ${worded(label)}`, { keys: [], items } as MenuLayout<never>)),
  place("Main Menu › File › New", { keys: [], items: NEW_ITEMS } as MenuLayout<never>),
  place("Project Switcher", PROJECT_SWITCHER as MenuLayout<never>),
  place("Tab Actions", TAB_MENU as MenuLayout<never>),
  place("Focus Mode Actions", FOCUS_MENU as MenuLayout<never>),
  place("Tool Window Options", TOOL_MENU as MenuLayout<never>),
  place("Entity", ENTITY_MENU as MenuLayout<never>),
  place("Kind of Entity", KIND_MENU as MenuLayout<never>),
  place("File", FILE_MENU as MenuLayout<never>),
  place("New File", NEW_FILE_MENU as MenuLayout<never>),
  place("Problem", PROBLEM_MENU as MenuLayout<never>),
  place("Source Not Taken", DRAFT_MENU as MenuLayout<never>),
  view("row", "Row"),
  view("import", "Import"),
  view("indirect", "Indirect Import"),
  view("prefix", "Prefix"),
  view("iri", "IRI"),
  view("title", "Section"),
  view("pill", "Ontology of a Row"),
  view("selection", "Selected Rows"),
  view("prefixSelection", "Selected Prefixes"),
  view("empty", "View"),
  view("reference", "Reference", false),
  view("path", "Path", false),
  view("catalog", "Catalog", false),
];

/** What only the mouse reaches, for now. */
const MOUSE_ONLY: readonly string[] = ["file.copyRelativePath", "reference.open", "reference.copyShortName"];

const placesOf = (action: AnyAction) => PLACES.filter(({ actions }) => actions.includes(action));
const byKeyboard = (action: AnyAction) => action.keys !== undefined || placesOf(action).some(({ keyboard }) => keyboard);

beforeEach(() => {
  app.info = { ...app.info, platform: "windows", developer: false };
});

const escaped = (text: string) => text.replace(/[|\\]/g, "\\$&");

function page(): string {
  const rows = ALL_ACTIONS.map((action) => {
    const at = placesOf(action).map(({ name, keyboard }) => (keyboard ? name : `${name} (mouse only)`));
    return `| ${escaped(nameOf(action, "windows"))} | \`${action.id}\` | ${shortcutOf(action, "windows") ?? "–"} | ${at.join(", ")} | ${byKeyboard(action) ? "yes" : "**no**"} |`;
  });
  return `# Actions and Their Places

<!-- Generated from the registry by \`just places\`; do not edit. -->

| Action | Id | Key | Menus | With the Keyboard |
| --- | --- | --- | --- | --- |
${rows.join("\n")}
`;
}

test("the_table_of_actions_and_places_is_current", () => {
  if (process.env.NOESIS_WRITE_PLACES) writeFileSync(FILE, page());
  expect(readFileSync(FILE, "utf8").replaceAll("\r\n", "\n"), "run `just places`").toBe(page());
});

test("every_menu_of_the_registry_is_a_place", () => {
  // The lists the registry collects its actions from are those of the table, so none is in no place.
  expect(ALL_ACTIONS.filter((action) => placesOf(action).length === 0).map(({ id }) => id)).toEqual([]);
  const known = new Set(ALL_ACTIONS);
  expect(PLACES.flatMap(({ actions }) => actions).filter((action) => action !== (newMenu as AnyAction) && !known.has(action)).map(({ id }) => id)).toEqual([]);
});

test("every_action_is_reachable_with_the_keyboard", () => {
  expect(ALL_ACTIONS.filter((action) => !byKeyboard(action)).map(({ id }) => id)).toEqual(MOUSE_ONLY);
});
