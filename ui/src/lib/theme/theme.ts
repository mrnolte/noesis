// `data-theme` on <html> selects tokens.css overrides; without the attribute, CSS follows the system theme. The
// theme comes with the user's settings (`settings.svelte.ts`).

import type { Theme } from "../api/bindings";

/** Applies `theme` to this page. */
export function applyTheme(theme: Theme) {
  const root = document.documentElement;
  if (theme === "System") delete root.dataset.theme;
  else root.dataset.theme = theme === "Dark" ? "dark" : "light";
}
