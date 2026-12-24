// What the windows follow of the user's settings: one value for the whole app, sent anew by the shell when it
// changes. The page holds no defaults of its own: a page mounts once it has the first value (`startPage`).

import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { commands, events, type UiSettingChange, type UiSettingsDto } from "./api/bindings";
import { call } from "./api/core";
import { Requests } from "./async/requests";
import { language } from "./i18n/i18n.svelte";
import { applyMotion } from "./theme/motion.svelte";
import { applyTheme } from "./theme/theme";

/** The settings this page follows; `null` until the first answer. */
export const uiSettings: { current: UiSettingsDto | null } = $state({ current: null });

/** Following the user's settings. */
export interface Following {
  /** Ends the following: nothing is taken any more. */
  stop(): void;
  /** Settles once the first value was taken; fails if the first answer failed before any change was heard. */
  first: Promise<void>;
}

/** Follows the user's settings: the first answer, then each change heard from any window; each value taken applies
 *  its theme and whether it moves, and names its language to the page (hyphenation, screen readers). */
export function followUiSettings(): Following {
  let taken: () => void = () => {};
  let failed: (err: unknown) => void = () => {};
  const first = new Promise<void>((resolve, reject) => {
    taken = resolve;
    failed = reject;
  });
  const take = (settings: UiSettingsDto) => {
    uiSettings.current = settings;
    applyTheme(settings.theme);
    applyMotion(settings.animations);
    document.documentElement.lang = language();
    taken();
  };
  const requests = new Requests();
  const asked = requests.next();
  const listening = events.uiSettingsChangedEvent(getCurrentWebviewWindow()).listen(({ payload }) => {
    if (!requests.alive) return;
    // A change heard is newer than the answer to the first question, which may come later.
    requests.next();
    take(payload);
  });
  // Asked only once it listens: a change made before the answer is in the answer, any later one is heard.
  void listening
    .then(async () => {
      if (!asked.current) return;
      const settings = await commands.uiSettings();
      if (asked.current) take(settings);
    })
    .catch((err) => {
      if (asked.current) failed(err);
    });
  return {
    stop: () => {
      requests.end();
      void listening.then((stop) => stop()).catch(() => {});
    },
    first,
  };
}

/** Changes one of the settings the windows follow; every window follows. */
export async function changeUiSetting(change: UiSettingChange): Promise<void> {
  await call(commands.changeUiSetting(change));
}
