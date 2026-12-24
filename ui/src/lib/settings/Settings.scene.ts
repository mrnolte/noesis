// The settings dialog with the options and pages of the core: each page, the end of the longest, one with what a row can
// say, the search with a number that does not fit, an option that waits for another, one changed elsewhere, and the
// dialog in a small window; in both themes and languages.

import { afterEach, test } from "vitest";
import { page as screen } from "vitest/browser";
import { PAGES, SCHEMA } from "../../test/settings";
import type { SettingLayer, SettingsStateDto, SettingValueDto } from "../api/bindings";
import { msg } from "../i18n/i18n.svelte";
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
          ? [{ layer: "Project", index: null, entry: null, message: msg("setting-form", { key: { type: "Code", value: key }, form: msg("form-choice", { names: "`reject`", last: "`accept`" }) }) }]
          : [],
    })),
  };
}

/** The dialog on `page` as the look has it, photographed as `name`. */
async function scene(look: Look, page: string, name: string, state = stateOf({}, {}, null), act: (ws: Workspace) => Promise<void> = async () => {}, pages = PAGES) {
  mockApp(look, (cmd, args) => {
    if (cmd === "settings_schema") return SCHEMA;
    if (cmd === "settings_pages") return pages;
    if (cmd === "check_setting") return { value: (args as { value: SettingValueDto }).value, faults: [] };
    if (cmd === "settings_state") return structuredClone(state);
    return undefined;
  });
  const ws = new Workspace();
  ws.project = projectInfo();
  ws.settingsPage = page;
  await mounted(SettingsDialog, { ws, onclose: () => {} }, async () => {
    await until(() => document.querySelector("[data-key]") !== null, "the options");
    await act(ws);
    await settled();
    await shoot(screen, `settings-${name}-${look.name}`);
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
    option?.problems.push({ layer: "Project", index: 2, entry: null, message: msg("setting-no-name-source", { entry: { type: "Code", value: "lable@en" }, key }) });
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

  // Lists of files, as a page of the project shows them.
  test(`scene_settings_files_${look.name}`, async () => {
    await screen.viewport(1000, 700);
    const options = ["project.exclude", "project.locked", "diagnostics.exclude"];
    const files: Values = {
      "project.exclude": { type: "List", value: ["drafts/old-machines.ttl", "vendor/a-very-long-folder-name-of-a-supplier/ontologies/modules/measurement-and-calibration.rdf"] },
      "project.locked": { type: "List", value: ["vendor"] },
    };
    const page = { id: "files", title: PAGES[0].title, group: null, sections: [{ title: null, options }] };
    await scene(look, "files", "files", stateOf({}, files, null), undefined, [page]);
  });

  test(`scene_settings_small_${look.name}`, async () => {
    await screen.viewport(700, 460);
    await scene(look, "editor-general", "small");
  });
}
