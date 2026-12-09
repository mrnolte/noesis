// The app keeps the user-wide theme; `data-theme` on <html> selects tokens.css overrides.
// Without the attribute, CSS follows the system theme.

import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { commands, events, type Theme } from "../api/bindings";
import { Requests } from "../async/requests";

/** Applies `theme` to this page. */
function applyTheme(theme: Theme) {
  const root = document.documentElement;
  if (theme === "System") delete root.dataset.theme;
  else root.dataset.theme = theme === "Dark" ? "dark" : "light";
}

/** Applies the kept theme and follows changes from any window; `onchange` hears each. Returns the stop, after which
 *  nothing applies any more. */
export function followTheme(onchange?: (theme: Theme) => void): () => void {
  const apply = (theme: Theme) => {
    applyTheme(theme);
    onchange?.(theme);
  };
  const requests = new Requests();
  const first = requests.next();
  void commands
    .theme()
    .then((theme) => {
      if (first.current) apply(theme);
    })
    .catch(() => {});
  const listening = events.themeChangedEvent(getCurrentWebviewWindow()).listen(({ payload }) => {
    if (!requests.alive) return;
    // A change heard is newer than the answer to the first question, which may come later.
    requests.next();
    apply(payload);
  });
  return () => {
    requests.end();
    void listening.then((stop) => stop()).catch(() => {});
  };
}
