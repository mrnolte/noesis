// Moving the focus through a list with the arrow keys, as menus do.

/**
 * Up and Down move the focus to the previous or next of `list`, round at the ends; from outside the list (e.g. the
 * buttons below it) Down goes to its first entry and Up to its last. `true` if the event was one.
 */
export function arrowFocus(list: HTMLElement[], event: KeyboardEvent): boolean {
  if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return false;
  event.preventDefault();
  const at = list.indexOf(document.activeElement as HTMLElement);
  const down = event.key === "ArrowDown";
  const next = at < 0 ? (down ? 0 : list.length - 1) : (at + (down ? 1 : -1) + list.length) % list.length;
  list[next]?.focus();
  return true;
}
