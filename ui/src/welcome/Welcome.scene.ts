// The welcome window: recent projects, one of them gone, and the page of the color themes, in both themes and languages.

import { test } from "vitest";
import { page } from "vitest/browser";
import type { RecentProject } from "../lib/api/bindings";
import { t } from "../lib/i18n/i18n.svelte";
import { LOOKS, mockApp, mounted, settled, shoot, until } from "../lib/scene";
import Welcome from "./Welcome.svelte";

const HOUR = 3_600_000;
/** Opened `hours` ago, so that the age shown never changes. */
const project = (name: string, folder: string, hours: number, missing = false): RecentProject => ({
  path: `/p/${folder}`,
  name,
  folder: true,
  opened_ms: Date.now() - hours * HOUR - 60_000,
  missing,
});

for (const look of LOOKS) {
  test(`scene_welcome_window_${look.name}`, async () => {
    // Names whose avatars take all the colors.
    const recent = [
      project("Acme Manufacturing", "acme-mfg", 2),
      project("Pizza", "pizza", 5),
      project("Sensor Network", "sensors", 26),
      project("Wine", "wine", 50),
      project("Marine Life", "marine", 75),
      project("Chemistry", "chemistry", 80),
      project("Provenance", "prov", 90),
      project("Units of Measure", "units", 100, true),
    ];
    mockApp(look, (cmd) => (cmd === "recent_projects" ? recent : undefined), "welcome");
    await mounted(Welcome, {}, async () => {
      await until(() => document.querySelectorAll('[role="listitem"]').length === recent.length, "the recent projects");
      await settled();
      await shoot(page, `welcome-window-${look.name}`);
      // Without the pointer, which would stay there for the next picture.
      (page.getByRole("button", { name: t("welcome-customize") }).first().element() as HTMLElement).click();
      await settled();
      await shoot(page, `welcome-window-customize-${look.name}`);
    });
  });
}
