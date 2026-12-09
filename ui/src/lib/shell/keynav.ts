// Moving the focus through a list with the arrow keys, as menus do.

/** Up and Down move the focus to the previous or next of `list`, round at the ends; `true` if the event was one. */
export function arrowFocus(list: HTMLElement[], event: KeyboardEvent): boolean {
  if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return false;
  event.preventDefault();
  const at = list.indexOf(document.activeElement as HTMLElement);
  const step = event.key === "ArrowDown" ? 1 : -1;
  list[(at + step + list.length) % list.length]?.focus();
  return true;
}
