// The settings dialog with the options and pages of the core: each page, the end of the longest, one with what a row can
// say, the search with a number that does not fit, an option that waits for another, one changed elsewhere, and the
// dialog in a small window; in both themes and languages.

import { afterEach, expect, test } from "vitest";
import { page as screen, userEvent } from "vitest/browser";
import { CATALOG, PAGES, SCHEMA } from "../../test/settings";
import type { SettingEntryDto, SettingLayer, SettingsStateDto, SettingValueDto, SuppressionDto } from "../api/bindings";
import { foreign, msg } from "../i18n/i18n.svelte";
import { type Look, LOOKS, mockApp, mounted, projectInfo, settled, shoot, until } from "../scene";
import { Workspace } from "../shell/workspace.svelte";
import SettingsDialog from "./SettingsDialog.svelte";

type Values = Record<string, SettingValueDto>;

/** What the core says with `mine` and `shared` in the files, and a value of the option `broken` that does not fit. */
function stateOf(mine: Values, shared: Values, broken: string | null): SettingsStateDto {
  return {
    project: "/p/acme-mfg",
    files: [
      { layer: "User", path: "/u/settings.toml", locked: null },
      { layer: "Project", path: "/p/acme-mfg/.noesis/settings.toml", locked: null },
      { layer: "ProjectLocal", path: "/p/acme-mfg/.noesis/settings.local.toml", locked: null },
    ],
    options: SCHEMA.map(({ key, default: value }) => ({
      key,
      value: shared[key] ?? mine[key] ?? value,
      origin: key in shared ? "Project" : key in mine ? "User" : "Default",
      set: ([["User", mine], ["Project", shared]] as [SettingLayer, Values][]).flatMap(([layer, values]) =>
        key in values ? [{ layer, value: values[key] }] : [],
      ),
      entries: [],
      problems:
        key === broken
          ? [{ layer: "Project", index: null, entry: null, side: null, message: msg("setting-form", { key: { type: "Code", value: key }, form: msg("form-choice", { names: "`reject`", last: "`accept`" }) }) }]
          : [],
    })),
  };
}

/** Rules and groups set by the user, in the project and on this computer, some of them wrongly. */
function ofRules(): SettingsStateDto {
  const state = stateOf({}, {}, null);
  const option = (key: string) => {
    const found = state.options.find((option) => option.key === key);
    if (!found) throw new Error(`no option ${key}`);
    return found;
  };
  const entry = (layer: SettingLayer, name: string, value: string | boolean): SettingEntryDto => ({
    layer,
    name,
    value: typeof value === "string" ? { type: "Text", value } : { type: "Bool", value },
    outside: false,
  });
  const rules = option("diagnostics.rules");
  rules.entries = [
    entry("User", "import.unused", false),
    entry("Project", "import.unresolved", "WeakWarning"),
    entry("Project", "no.such-rule", false),
    entry("ProjectLocal", "import.unresolved", false),
    entry("Project", "prefix.unused", "Error"),
  ];
  rules.problems = [
    { layer: "Project", index: null, entry: "no.such-rule", side: null, message: msg("setting-no-rule", { rule: { type: "Code", value: "no.such-rule" } }) },
    { layer: "ProjectLocal", index: null, entry: "prefix.unused", side: null, message: foreign("„Nope“") },
  ];
  option("diagnostics.groups").entries = [entry("Project", "prefixes", false), entry("ProjectLocal", "prefixes", false)];
  return state;
}

/** Files and language targets of the project, some without a file or wrong. */
function ofProject(): SettingsStateDto {
  const list = (...value: string[]): SettingValueDto => ({ type: "List", value });
  const state = stateOf(
    {},
    {
      "project.exclude": list("drafts/old-machines.ttl", "vendor/a-very-long-folder-name-of-a-supplier/ontologies/modules/measurement-and-calibration.rdf"),
      "project.locked": list("imports"),
      "diagnostics.exclude": list("imports", "drafts"),
    },
    null,
  );
  const option = (key: string) => {
    const found = state.options.find((option) => option.key === key);
    if (!found) throw new Error(`no option ${key}`);
    return found;
  };
  option("project.locked").set.push({ layer: "ProjectLocal", value: list("imports", "ontologies/mfg.ttl") });
  const targets = option("language.target");
  const entry = (name: string, ontology: string[], closure: string[]): SettingEntryDto => ({ layer: "Project", name, value: { type: "Targets", value: { ontology, closure } }, outside: false });
  targets.entries = [entry("ontologies/mfg.ttl", ["DL", "ALCROIQ(D)"], ["ALX"]), entry("ontologies/moved-to-another-folder.ttl", ["EL"], []), { ...entry("/shared/ontologies/units.ttl", ["QL"], []), outside: true }];
  const why = msg("target-no-name", { text: { type: "Text", value: "ALX" }, why: { type: "Message", value: msg("name-letter") } });
  targets.problems = [
    { layer: "Project", index: null, entry: "ontologies/mfg.ttl", side: "Closure", message: why },
    { layer: "Project", index: null, entry: "ontologies/moved-to-another-folder.ttl", side: null, message: msg("target-no-file") },
  ];
  return state;
}

/** Chooses the rule `id` in the tree, with all of the tree and the rule in sight. */
async function chooseRule(id: string) {
  document.querySelector<HTMLElement>(`[role="treeitem"][data-key="rule:${id}"]`)?.click();
  await until(() => document.querySelector(`[data-rule="${id}"]`) !== null, "the rule");
  document.querySelector(".rules .panes")?.scrollIntoView({ block: "end" });
}

/** Waits until the excluded files say that they are not there: that moves what follows. */
const withoutFile = () => until(() => document.querySelectorAll('[data-key="project.exclude"] .told').length === 2, "the entries without a file");

/** The dialog on `page` as the look has it, photographed as `name`. */
async function scene(look: Look, page: string, name: string, state = stateOf({}, {}, null), act: (ws: Workspace) => Promise<void> = async () => {}, pages = PAGES, suppressions: SuppressionDto[] = []) {
  await dialogOn(look, page, state, pages, suppressions, async (ws) => {
    await act(ws);
    await settled();
    await shoot(screen, `settings-${name}-${look.name}`);
  });
}

/** Runs `act` with the dialog open on `page`. */
async function dialogOn(look: Look, page: string, state: ReturnType<typeof stateOf>, pages: typeof PAGES, suppressions: SuppressionDto[], act: (ws: Workspace) => Promise<void>) {
  mockApp(look, (cmd, args) => {
    if (cmd === "settings_schema") return SCHEMA;
    if (cmd === "settings_pages") return pages;
    if (cmd === "rule_catalog") return CATALOG;
    if (cmd === "suppressions") return suppressions;
    if (cmd === "check_setting") return { value: (args as { value: SettingValueDto }).value, faults: [] };
    if (cmd === "entries_with_file") return (args as { entries: string[] }).entries.map((entry) => entry === "imports");
    if (cmd === "read_language_target") return (args as { text: string }).text;
    if (cmd === "settings_state") return structuredClone(state);
    return undefined;
  });
  const ws = new Workspace();
  ws.project = projectInfo();
  ws.settingsPage = page;
  await mounted(SettingsDialog, { ws, onclose: () => {} }, async () => {
    await until(() => document.querySelector("[data-key]") !== null, "the options");
    await act(ws);
  });
  ws.stop();
}

afterEach(() => screen.viewport(1280, 800));

for (const look of LOOKS) {
  for (const { id } of PAGES) {
    test(`scene_settings_${id}_${look.name}`, async () => {
      await screen.viewport(1000, 700);
      await scene(look, id, id);
    });
  }

  // The end of the longest page.
  test(`scene_settings_end_${look.name}`, async () => {
    await screen.viewport(1000, 700);
    await scene(look, "editor-general", "end", stateOf({ "save.after_idle": { type: "Bool", value: true } }, {}, null), async () => {
      document.querySelector('[data-key="tasks.idle"]')?.scrollIntoView({ block: "end" });
    });
  });

  // The order of the rows and the properties that come first.
  test(`scene_settings_order_${look.name}`, async () => {
    await screen.viewport(1000, 700);
    await scene(look, "editor-general", "order", undefined, async () => {
      document.querySelector('[data-key="editor.annotation_order"]')?.scrollIntoView({ block: "end" });
    });
  });

  // Values of the user and the project, one below the other, a risk and a value of a file that does not fit.
  test(`scene_settings_details_${look.name}`, async () => {
    await screen.viewport(1000, 700);
    const user: Values = { "write.missing_declarations": { type: "Text", value: "add" } };
    const project: Values = { "write.read_back": { type: "Bool", value: false }, "write.missing_declarations": { type: "Text", value: "ask" } };
    await scene(look, "formatting", "details", stateOf(user, project, "write.reads_differently"), async () => {
      document.querySelector<HTMLElement>('[data-key="write.missing_declarations"] .layers button')?.click();
    });
  });

  test(`scene_settings_search_${look.name}`, async () => {
    await screen.viewport(1000, 700);
    await scene(look, "editor-general", "search", undefined, async () => {
      await screen.getByRole("textbox").first().fill("popup");
      await until(() => document.querySelector('[data-key="popups.hover_open"] input') !== null, "the hits");
      const field = document.querySelector<HTMLInputElement>('[data-key="popups.hover_open"] input');
      if (!field) throw new Error("no field");
      field.value = "9000";
      field.dispatchEvent(new Event("input", { bubbles: true }));
    });
  });

  // An option that waits for another one, which only the search shows.
  test(`scene_settings_waits_${look.name}`, async () => {
    await screen.viewport(1000, 700);
    await scene(look, "editor-general", "waits", undefined, async () => {
      await screen.getByRole("textbox").first().fill("save.");
      await until(() => document.querySelector('[data-key="save.idle_seconds"]') !== null, "the option that waits");
    });
  });

  // An option changed here and elsewhere, and one changed here whose file can no longer be changed.
  test(`scene_settings_elsewhere_${look.name}`, async () => {
    await screen.viewport(1000, 700);
    const state = stateOf({}, {}, null);
    await scene(look, "formatting", "elsewhere", state, async (ws) => {
      document.querySelector<HTMLInputElement>('[data-key="write.read_back"] input')?.click();
      const missing = document.querySelector('[data-key="write.missing_declarations"]');
      missing?.querySelector<HTMLElement>(".layers button:last-child")?.click();
      await settled();
      missing?.querySelector<HTMLInputElement>("label:last-child input")?.click();
      const project = state.files.find(({ layer }) => layer === "Project");
      const readBack = state.options.find(({ key }) => key === "write.read_back");
      if (!project || !readBack) throw new Error("no option");
      project.locked = msg("setting-newer", { version: "2" });
      readBack.set = [{ layer: "User", value: { type: "Bool", value: true } }];
      ws.resyncs++;
      await until(() => document.querySelector(".elsewhere") !== null, "the change elsewhere");
    });
  });

  // Sources of several forms, and one that reads as none.
  test(`scene_settings_sources_${look.name}`, async () => {
    await screen.viewport(1000, 700);
    const names: SettingValueDto = {
      type: "Names",
      value: [
        { type: "Label", value: { type: "Project" } },
        { type: "Property", value: { iri: "http://purl.obolibrary.org/obo/IAO_0000589", lang: { type: "Tag", value: "de" } } },
        { type: "Unread", value: "lable@en" },
        { type: "PrefLabel", value: { type: "Any" } },
        { type: "Prefixed" },
      ],
    };
    const state = stateOf({}, { "rendering.names": names }, null);
    const key = { type: "Code" as const, value: "rendering.names" };
    const option = state.options.find((option) => option.key === "rendering.names");
    option?.problems.push({ layer: "Project", index: 2, entry: null, side: null, message: msg("setting-no-name-source", { entry: { type: "Code", value: "lable@en" }, key }) });
    await scene(look, "rendering", "sources", state);
  });

  // The namespaces of single ontologies, and a new row.
  test(`scene_settings_namespaces_${look.name}`, async () => {
    await screen.viewport(1000, 700);
    const value: [string, string][] = [
      ["acme-mfg.ttl", "http://example.org/acme#"],
      ["https://spec.industrialontologies.org/ontology/core/Core/", "iof-core:"],
    ];
    await scene(look, "new-entities", "namespaces", stateOf({}, { "new_entities.namespaces": { type: "Map", value } }, null), async () => {
      document.querySelector<HTMLElement>('[data-key="new_entities.namespaces"] .add')?.click();
      await settled();
      document.querySelector('[data-key="new_entities.namespaces"]')?.scrollIntoView({ block: "end" });
    });
  });

  // What new entities get, with numbers on: the first IDs, the range of this computer, kinds and their ontologies.
  for (const [name, end] of [
    ["numbers", "new_entities.id_range"],
    ["annotations", "new_entities.targets"],
  ]) {
    test(`scene_settings_${name}_${look.name}`, async () => {
      await screen.viewport(1000, 700);
      const on: SettingValueDto = { type: "Bool", value: true };
      const map = (...value: [string, string][]): SettingValueDto => ({ type: "Map", value });
      const user: Values = { "new_entities.creator": on, "new_entities.created": on, "new_entities.creator_iri": { type: "Text", value: "https://orcid.org/0000-0002-1825-0097" } };
      const project: Values = {
        "new_entities.auto_id": on,
        "new_entities.first_id": { type: "Text", value: "ACME_0000001" },
        "new_entities.first_ids": map(["https://w3id.org/acme/measurement-and-calibration", "MEASURE_00100"]),
        "new_entities.name_case": map(["individual", "upper"], ["annotation_property", "as_typed"]),
        "new_entities.targets": map(["individual", "acme-mfg.ttl"], ["data_property", "measurement-and-calibration.rdf"]),
      };
      const state = stateOf(user, project, null);
      const range = state.options.find(({ key }) => key === "new_entities.id_range");
      range?.set.push({ layer: "ProjectLocal", value: { type: "Text", value: "2000-2999" } });
      await scene(look, "new-entities", name, state, async () => {
        document.querySelector(`[data-key="${end}"]`)?.scrollIntoView({ block: "end" });
      });
    });
  }

  // Lists of files: long paths, some that name no file, and one that only counts on this computer.
  test(`scene_settings_files_${look.name}`, async () => {
    await screen.viewport(1000, 700);
    await scene(look, "project", "files", ofProject(), withoutFile);
  });

  // The targets of the ontologies, one side wrong, those of one outside the project, and below them those of a file
  // that is gone.
  test(`scene_settings_targets_${look.name}`, async () => {
    await screen.viewport(1000, 700);
    await scene(look, "project", "targets", ofProject(), async () => {
      await withoutFile();
      document.querySelector('[data-key="language.target"]')?.scrollIntoView({ block: "end" });
    });
  });

  test(`scene_settings_target_popup_${look.name}`, async () => {
    await screen.viewport(1000, 700);
    await scene(look, "project", "target-popup", ofProject(), async () => {
      await withoutFile();
      document.querySelector('[data-key="language.target"]')?.scrollIntoView({ block: "end" });
      document.querySelectorAll<HTMLElement>('[data-entry="ontologies/mfg.ttl"] .pill')[0]?.click();
      await until(() => document.querySelector(".tpop .read:not(:empty)") !== null, "the choice of targets");
    });
  });

  // The folders that are not checked, between the rules and the suppressions.
  test(`scene_settings_unchecked_${look.name}`, async () => {
    await screen.viewport(1000, 700);
    await scene(look, "inspections", "unchecked", ofProject(), async () => {
      await until(() => document.querySelector(".suppressed .none") !== null, "the suppressions");
      await until(() => document.querySelector('[data-key="diagnostics.exclude"] .told') !== null, "the entry without a file");
      document.querySelector('[data-key="diagnostics.exclude"]')?.scrollIntoView({ block: "center" });
    });
  });

  // Rules of the project over those of the user, one with a value of this computer.
  test(`scene_settings_rules_${look.name}`, async () => {
    await screen.viewport(1000, 700);
    await scene(look, "inspections", "rules", ofRules(), () => chooseRule("import.unresolved"));
  });

  // A rule with an option of its own, in a group turned off, and a wrong value.
  test(`scene_settings_rules_off_${look.name}`, async () => {
    await screen.viewport(1000, 700);
    await scene(look, "inspections", "rules-off", ofRules(), () => chooseRule("prefix.unused"));
  });

  // The severities a rule can have, with the one of the user.
  test(`scene_settings_rules_severities_${look.name}`, async () => {
    await screen.viewport(1000, 700);
    await scene(look, "inspections", "rules-severities", ofRules(), async () => {
      await chooseRule("import.unresolved");
      // Not by the pointer: the frame of the focus in the scenes after it would depend on it.
      document.querySelector<HTMLElement>(".rules .detail [role=combobox]")!.click();
      await until(() => document.querySelector("[role=listbox]") !== null, "the severities");
    });
  });

  // The example of a rule with a line longer than its column, also in the smallest window.
  for (const [name, width, height] of [
    ["example", 1000, 700],
    ["example-small", 640, 420],
  ] as const) {
    test(`scene_settings_example_${width}_${look.name}`, async () => {
      await screen.viewport(width, height);
      await scene(look, "inspections", name, undefined, async () => {
        await chooseRule("meta.version-mismatch");
        // Few rules: the text of a row that lies across the edge of the window cannot be judged.
        if (width < 1000) await screen.elementLocator(document.querySelector(".rules .filter .in")!).fill("version");
        [...document.querySelectorAll(".rules .detail pre")].at(-1)?.scrollIntoView({ block: "end" });
      });
    });
  }

  // The user's rules in a project that leaves them out.
  test(`scene_settings_rules_personal_${look.name}`, async () => {
    await screen.viewport(1000, 700);
    const state = ofRules();
    const option = state.options.find(({ key }) => key === "diagnostics.user_rules");
    option?.set.push({ layer: "Project", value: { type: "Bool", value: false } });
    await scene(look, "inspections", "rules-personal", state, async () => {
      document.querySelector<HTMLElement>('[data-key="diagnostics.rules"] .layers button')?.click();
    });
  });

  // Entries that name no rule, and suppressions: orphaned, of a long place, and one marked to go.
  test(`scene_settings_suppressed_${look.name}`, async () => {
    await screen.viewport(1000, 700);
    const of = (index: number, rule: string, file: string, place: SuppressionDto["place"], stale: SuppressionDto["stale"] = null): SuppressionDto => ({ index, rule, file, at: String(index), place, stale });
    const machine = { type: "Entity" as const, value: "http://example.org/acme#Maschine" };
    const axiom = { type: "Code" as const, value: "Werkzeugmaschine SubClassOf (hatBestandteil some Spindelantriebseinheit) and (wirdGewartetVon only Instandhaltungsabteilung)" };
    const suppressions = [
      of(0, "prefix.unused", "acme-mfg.ttl", msg("suppression-place-prefix", { prefix: { type: "Code", value: "prov" } })),
      of(1, "prefix.unused", "vendor/a-very-long-folder-name-of-a-supplier/measurement-and-calibration.rdf", msg("suppression-place-file")),
      of(2, "owl.undeclared-entity", "acme-mfg.ttl", msg("suppression-place-in-axiom", { entity: machine, axiom })),
      of(3, "import.unused", "old.ttl", msg("suppression-place-file"), msg("suppression-stale-file")),
      of(4, "no.such-rule", "acme-mfg.ttl", msg("suppression-place-file"), msg("suppression-stale-rule")),
    ];
    const act = async () => {
      await until(() => document.querySelector("[data-suppressed]") !== null, "the suppressions");
      document.querySelectorAll<HTMLElement>("[data-suppressed]")[1]?.click();
      await settled();
      document.querySelector(".suppressed")?.scrollIntoView({ block: "end" });
    };
    await scene(look, "inspections", "suppressed", ofRules(), act, PAGES, suppressions);
  });

  test(`scene_settings_suppressed_none_${look.name}`, async () => {
    await screen.viewport(1000, 700);
    await scene(look, "inspections", "suppressed-none", undefined, async () => {
      await until(() => document.querySelector(".suppressed .none") !== null, "the empty list");
      document.querySelector(".suppressed")?.scrollIntoView({ block: "end" });
    });
  });

  test(`scene_settings_small_${look.name}`, async () => {
    await screen.viewport(700, 460);
    await scene(look, "editor-general", "small");
  });
}

test.each([[1000, 700], [640, 420]])("rules_begin_right_of_the_box_of_their_group: %i × %i", async (width, height) => {
  await screen.viewport(width, height);
  for (const look of LOOKS.filter(({ theme }) => theme === "light")) {
    await dialogOn(look, "inspections", ofRules(), PAGES, [], async () => {
      await settled();
      const tree = document.querySelector<HTMLElement>("[role=dialog] [role=tree]")!;
      const box = (row: Element) => row.querySelector("input")!.getBoundingClientRect();
      const rows = [...tree.querySelectorAll('[role="treeitem"]')];
      const group = rows.find((row) => row.getAttribute("aria-level") === "1")!;
      const rules = rows.filter((row) => row.getAttribute("aria-level") === "2");
      expect(rules.length).toBeGreaterThan(3);
      for (const rule of rules) expect(box(rule).left, rule.textContent!).toBeGreaterThanOrEqual(box(group).right);
      expect(tree.scrollWidth - tree.clientWidth, "wider than its room").toBe(0);
      const names = rules.map((rule) => rule.querySelector(".name")!.getBoundingClientRect().width);
      expect(Math.min(...names), "room for the names").toBeGreaterThan(80);
    });
  }
});

test.each([[1000, 700], [640, 420]])("an_example_shows_whole_and_copies_as_it_is_written: %i × %i", async (width, height) => {
  await screen.viewport(width, height);
  const rules = CATALOG.flatMap(({ rules }) => rules).filter(({ example }) => example !== null);
  for (const look of LOOKS.filter(({ theme }) => theme === "light")) {
    await dialogOn(look, "inspections", stateOf({}, {}, null), PAGES, [], async () => {
      let broken = 0;
      for (const { id, example } of rules) {
        await chooseRule(id);
        const detail = document.querySelector<HTMLElement>(".rules .detail")!;
        expect(detail.scrollWidth - detail.clientWidth, `${id}: wider than its room`).toBe(0);
        const shown = [...detail.querySelectorAll("pre")];
        const texts = [example!.found, example!.corrected].filter((text) => text !== null);
        expect(shown.length).toBe(texts.length);
        for (const [at, pre] of shown.entries()) {
          expect(pre.scrollWidth - pre.clientWidth, `${id}: cut off`).toBe(0);
          getSelection()!.selectAllChildren(pre);
          expect(getSelection()!.toString(), id).toBe(texts[at]);
          const lines = [...pre.children];
          expect(lines.map((line) => line.textContent).join(""), id).toBe(texts[at]);
          for (const line of lines) {
            const range = document.createRange();
            range.selectNodeContents(line);
            // Where its text begins, and where each further row of it does.
            const text = line.textContent!;
            const begin = text.search(/\S/);
            if (begin < 0) continue;
            range.setStart(line.firstChild!, begin);
            const rows = [...range.getClientRects()].filter(({ width }) => width > 0);
            for (const row of rows.filter(({ top }) => top > rows[0].top + 2)) {
              broken++;
              expect(row.left, `${id}: ${text}`).toBeGreaterThan(rows[0].left + 5);
            }
          }
        }
      }
      getSelection()!.removeAllRanges();
      expect(broken, "lines that go on in a further row").toBeGreaterThan(3);
    });
  }
});

test("the_switch_of_an_option_does_not_cover_its_choices_in_a_small_dialog", async () => {
  await screen.viewport(660, 440);
  const look = LOOKS.find(({ name }) => name === "light-de")!;
  await dialogOn(look, "formatting", stateOf({}, {}, null), PAGES, [], async () => {
    const content = document.querySelector<HTMLElement>("[role=dialog] .content")!;
    await settled();
    expect(content.scrollWidth - content.clientWidth, "wider than its room").toBe(0);
  });
});

for (const look of LOOKS.filter(({ language }) => language === "English")) {
  test(`the_background_of_the_chosen_rule_is_that_of_every_list: ${look.name}`, async () => {
    await dialogOn(look, "inspections", ofRules(), PAGES, [], async () => {
      await chooseRule("import.unresolved");
      const tree = document.querySelector<HTMLElement>("[role=dialog] [role=tree]")!;
      const row = tree.querySelector<HTMLElement>('[aria-selected="true"]')!;
      const probe = document.createElement("i");
      document.body.append(probe);
      const color = (token: string) => ((probe.style.background = `var(${token})`), getComputedStyle(probe).backgroundColor);
      const [active, idle] = [color("--bg-select"), color("--bg-select-idle")];
      probe.remove();
      const shown = () => [getComputedStyle(row).backgroundColor, getComputedStyle(row).boxShadow];
      tree.focus();
      await settled();
      expect(shown()).toEqual([active, "none"]);
      document.querySelector<HTMLElement>(".rules .filter input")!.focus();
      await settled();
      expect(shown()).toEqual([idle, "none"]);
      await userEvent.hover(row);
      expect(shown()).toEqual([idle, "none"]);
    });
  });
}

test.each([[1000, 700], [640, 420]])("the_severities_show_whole_beside_their_field: %i × %i", async (width, height) => {
  await screen.viewport(width, height);
  for (const look of LOOKS.filter(({ theme }) => theme === "light")) {
    await dialogOn(look, "inspections", ofRules(), PAGES, [], async () => {
      await chooseRule("import.unresolved");
      const field = document.querySelector<HTMLElement>(".rules .detail [role=combobox]")!;
      // At the lower edge of the window, and at the upper one.
      for (const block of ["end", "start"] as const) {
        field.scrollIntoView({ block });
        await userEvent.click(field);
        await until(() => document.querySelector("[role=listbox]") !== null, "the severities");
        await settled();
        const [at, list] = [field, document.querySelector(".pop")!].map((element) => element.getBoundingClientRect());
        expect(list.top >= at.bottom || list.bottom <= at.top, "covers its field").toBe(true);
        expect(list.width).toBeGreaterThanOrEqual(at.width);
        for (const option of document.querySelectorAll("[role=option]")) {
          const box = option.getBoundingClientRect();
          expect(box.top >= 0 && box.bottom <= height && box.right <= width, option.textContent!).toBe(true);
          expect(option.scrollWidth - option.clientWidth, `${option.textContent}: cut off`).toBe(0);
        }
        // A press beside it shuts the list alone, and the field keeps the keys.
        await userEvent.click(document.querySelector<HTMLElement>(".anchored .back")!, { position: { x: 2, y: 2 } });
        expect(document.querySelector("[role=listbox]")).toBeNull();
        expect(document.querySelector("[role=dialog]")).not.toBeNull();
        expect(document.activeElement).toBe(field);
      }
    });
  }
});
