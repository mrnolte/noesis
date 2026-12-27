// When the focus has left a tool window: the dividers of its area count as a part of it.

/** The focus left tool window `id` or a divider of it: calls `left` unless it went to its other parts, to a menu or to
 *  another application. */
export function afterFocus(id: string, left: () => void) {
  setTimeout(() => {
    if (!document.hasFocus()) return;
    if (document.activeElement?.closest(`[data-tool="${id}"], [data-divides~="${id}"], .menu-pop`)) return;
    left();
  }, 0);
}
