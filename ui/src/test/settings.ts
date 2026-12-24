// The options and the pages of the settings as the core has them, from the snapshots of its tests.

import pagesText from "../../../crates/api/tests/snapshots/settings__pages_export_is_current.snap?raw";
import schemaText from "../../../crates/api/tests/snapshots/settings__schema_export_is_current.snap?raw";
import type { SettingSpecDto, SettingsPageDto } from "../lib/api/bindings";

/** The JSON of a snapshot of the core, after its head. */
const exported = (text: string) => JSON.parse(text.replaceAll("\r\n", "\n").split("\n---\n")[1]);

export const SCHEMA: SettingSpecDto[] = exported(schemaText);
export const PAGES: SettingsPageDto[] = exported(pagesText);
