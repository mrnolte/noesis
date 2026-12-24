// The settings dialog with the options and pages of the core: each page, the end of the longest, one with what a row can say, the search with a
// number that does not fit, and the dialog in a small window; in both themes and languages.

import { afterEach, test } from "vitest";
import { page as screen } from "vitest/browser";
import pagesText from "../../../../crates/api/tests/snapshots/settings__pages_export_is_current.snap?raw";
import schemaText from "../../../../crates/api/tests/snapshots/settings__schema_export_is_current.snap?raw";
import type { SettingLayer, SettingSpecDto, SettingsPageDto, SettingsStateDto, SettingValueDto } from "../api/bindings";
import { type Look, LOOKS, mockApp, mounted, projectInfo, settled, shoot, until } from "../scene";
import { Workspace } from "../shell/workspace.svelte";
import SettingsDialog from "./SettingsDialog.svelte";

/** The JSON of a snapshot of the core, after its head. */
const exported = (text: string) => JSON.parse(text.replaceAll("\r\n", "\n").split("\n---\n")[1]);
const SCHEMA: SettingSpecDto[] = exported(schemaText);
const PAGES: SettingsPageDto[] = exported(pagesText);

type Values = Record<string, SettingValueDto>;

/** What the core says with `user` and `project` in the files, and a value of the option `broken` that does not fit. */
function stateOf(user: Values, project: Values, broken: string | null): SettingsStateDto {
  return {
    project: "/p/acme-mfg",
    files: [
      { layer: "User", path: "/u/settings.toml", locked: null },
      { layer: "Project", path: "/p/acme-mfg/.noesis/settings.toml", locked: null },
    ],
    options: SCHEMA.map(({ key, default: value }) => ({
      key,
      value: project[key] ?? user[key] ?? value,
      origin: key in project ? "Project" : key in user ? "User" : "Default",
      set: ([["User", user], ["Project", project]] as [SettingLayer, Values][]).flatMap(([layer, values]) => (key in values ? [{ layer, value: values[key] }] : [])),
      problems:
        key === broken
          ? [{ layer: "Project", message: { id: "setting-form", args: { key: { type: "Code", value: key }, form: { type: "Text", value: "`reject`, `accept`" } } } }]
          : [],
    })),
  };
}

/** The dialog on `page` as the look has it, photographed as `name`. */
async function scene(look: Look, page: string, name: string, state = stateOf({}, {}, null), act: () => Promise<void> = async () => {}) {
  mockApp(look, (cmd) => {
    if (cmd === "settings_schema") return SCHEMA;
    if (cmd === "settings_pages") return PAGES;
    if (cmd === "settings_state") return state;
    return undefined;
  });
  const ws = new Workspace();
  ws.project = projectInfo();
  ws.settingsPage = page;
  await mounted(SettingsDialog, { ws, onclose: () => {} }, async () => {
    await until(() => document.querySelector("[data-key]") !== null, "the options");
    await act();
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

  test(`scene_settings_small_${look.name}`, async () => {
    await screen.viewport(700, 460);
    await scene(look, "editor-general", "small");
  });
}
