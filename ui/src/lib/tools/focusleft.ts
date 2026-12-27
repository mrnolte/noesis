// When the focus has left a tool window: the dividers of its area count as a part of it.

import type { ToolId, ToolLayout } from "./layout.svelte";

/** The focus left tool window `id` or a divider of it: tells `layout` unless it went to its other parts, to a menu or to
 *  another application. `id` is the one the focus left, whatever the component shows by then: the window may be gone. */
export function afterFocus(id: ToolId, layout: Pick<ToolLayout, "focusLeft">) {
  setTimeout(() => {
    if (!document.hasFocus()) return;
    if (document.activeElement?.closest(`[data-tool="${id}"], [data-divides~="${id}"], .menu-pop`)) return;
    layout.focusLeft(id);
  }, 0);
}
