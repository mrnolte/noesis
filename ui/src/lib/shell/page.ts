// The start of every page of the app: errors reach the native log, the browser's own menu and tooltips give way to
// the app's, and the page mounts once it has the user's settings, so that it never acts on settings it does not know
// (saving by itself, a kept answer, the theme).

import { type Component, mount } from "svelte";
import { installTooltips } from "../popup/tooltip";
import { followUiSettings } from "../settings.svelte";
import { noBrowserMenu } from "./contextmenu";
import { logError, reportErrors } from "./errors";

/** How long a page waits for the user's settings before it mounts without them. */
const SETTINGS_WAIT_MS = 5000;

/** Mounts `component` into `#app` once the user's settings are there; without them (the first answer failed or did
 *  not come in time) it mounts all the same and the failure goes to the log. */
export function startPage(component: Component): void {
  reportErrors();
  const target = document.getElementById("app");
  if (target === null) throw new Error("missing #app element");
  noBrowserMenu();
  installTooltips();
  // The page follows the settings as long as it lives.
  let late: ReturnType<typeof setTimeout> | undefined;
  const waited = new Promise<never>((_, reject) => {
    late = setTimeout(() => reject(new Error(`no settings after ${SETTINGS_WAIT_MS} ms`)), SETTINGS_WAIT_MS);
  });
  void Promise.race([followUiSettings().first, waited])
    .catch((err) => logError(err, "settings"))
    .finally(() => {
      clearTimeout(late);
      mount(component, { target });
    });
}
