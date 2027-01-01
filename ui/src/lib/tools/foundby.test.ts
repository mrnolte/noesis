import { mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, beforeEach, expect, it } from "vitest";
import { cleanUp } from "../../test/helpers";
import type { Diagnostic, EntityName, LanguageItem, Location, TokenDto } from "../api/bindings";
import { foreign, msg } from "../i18n/i18n.svelte";
import { endNames, EntityNames, showNames } from "../names.svelte";
import { itemFoundBy, problemFoundBy } from "./foundby";

const [CONTROLS, MACHINE, BARE] = ["https://e.org/mfg#controls", "https://e.org/mfg#Machine", "https://e.org/x/Bare"];
const KNOWN: Record<string, EntityName> = {
  [CONTROLS]: { text: "steuert", short: "mfg:controls", shared: null, own: true },
  [MACHINE]: { text: "Maschine", short: "mfg:Machine", shared: null, own: true },
  // No document has a prefix for it.
  [BARE]: { text: "leer", short: `<${BARE}>`, shared: null, own: true },
};
let names: EntityNames;

beforeEach(async () => {
  mockIPC((command, args) => (command === "entity_names" ? { revision: 1, settled: true, names: (args as { iris: string[] }).iris.map((iri) => KNOWN[iri]) } : null));
  names = new EntityNames();
  showNames(names);
  await names.load(Object.keys(KNOWN));
});
afterEach(() => cleanUp({ afterUnmount: () => endNames(names) }));

const at = (iri: string | null, file = "/p/mfg.ttl"): Location => ({
  file,
  line: 5,
  column: 1,
  range: null,
  doc: 3,
  axiom: null,
  anchor: iri === null ? null : { type: "Entity", doc: 3, iri },
  view: null,
});
const problem = (iri: string, ...places: Location[]): Diagnostic => ({
  id: "d1",
  rule: "modeling.missing-inverse",
  severity: "Info",
  locations: places.length > 0 ? places : [at(iri)],
  message: msg("foreign", { text: { type: "Entity", value: iri } }),
  detail: null,
  related: [],
  fixes: [],
  suppressible: true,
});

it("a_problem_found_by_a_form_that_does_not_show_tells_which", () => {
  const d = problem(CONTROLS);
  expect(problemFoundBy("CONTROLS", d, [])).toBe("mfg:controls");
  expect(problemFoundBy("e.org/mfg", d, [])).toBe(CONTROLS);
  // Without a prefix the whole IRI, without brackets.
  expect(problemFoundBy("bare", problem(BARE), [])).toBe(BARE);
  // Of a further place too.
  expect(problemFoundBy("machine", problem(CONTROLS, at(CONTROLS), at(MACHINE)), [])).toBe("mfg:Machine");
  // What else the search looks in.
  expect(problemFoundBy("missing-inv", d, [])).toBe("modeling.missing-inverse");
  expect(problemFoundBy("mfg.ttl", d, [])).toBe("mfg.ttl");
});

it("nothing_is_told_where_the_text_shows_or_none_is_searched", () => {
  const d = problem(CONTROLS, at(CONTROLS), at(MACHINE, "/p/other.ttl"));
  // `steuert`, and „Maschine“ and its file at the further place.
  for (const query of ["", "  ", "Steuer", "masch", "other.ttl"]) expect(problemFoundBy(query, d, []), query).toBeNull();
  // The title of the group, or of the rule.
  expect(problemFoundBy("mfg", d, ["mfg.ttl"])).toBeNull();
  // Not (yet) what the rows are of.
  expect(problemFoundBy("nowhere", d, [])).toBeNull();
});

const token = (iri: string, text: string): TokenDto => ({ type: "Entity", kind: "Class", iri, text, label: null }) as TokenDto;
const item = (tokens: TokenDto[] | null, iri: string | null = null): LanguageItem =>
  ({
    message: iri === null ? null : msg("foreign", { text: { type: "Entity", value: iri } }),
    row: tokens && { tokens },
    location: null,
    category: foreign("Inverse Property"),
    mark: null,
  }) as unknown as LanguageItem;

it("an_axiom_of_the_language_window_found_as_it_is_written_tells_it", () => {
  const axiom = item([token(MACHINE, ":Machine"), { type: "Space", text: " " } as TokenDto, { type: "Keyword", text: "SubClassOf" } as TokenDto, { type: "Space", text: " " } as TokenDto, token(CONTROLS, ":controls")]);
  expect(itemFoundBy("controls", axiom)).toBe(":controls");
  // Across the words.
  expect(itemFoundBy(":machine sub", axiom)).toBe(":Machine SubClassOf :controls");
  for (const query of ["", "steuert", "maschine sub", "inverse"]) expect(itemFoundBy(query, axiom), query).toBeNull();
  const sentence = item(null, MACHINE);
  expect(itemFoundBy("machine", sentence)).toBe("mfg:Machine");
  expect(itemFoundBy("e.org", sentence)).toBe(MACHINE);
  expect(itemFoundBy("maschine", sentence)).toBeNull();
});
