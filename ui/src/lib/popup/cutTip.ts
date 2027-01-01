// The whole text of a line that is cut off, as its tooltip.

/** Gives `node` the tooltip `text` while it cuts its line off. */
export function cutTip(node: HTMLElement, text: string) {
  const set = () => {
    if (node.scrollWidth > node.clientWidth) node.setAttribute("data-tip", text);
    else node.removeAttribute("data-tip");
  };
  const observer = typeof ResizeObserver === "function" ? new ResizeObserver(set) : null;
  observer?.observe(node);
  return {
    update(next: string) {
      text = next;
      set();
    },
    destroy: () => observer?.disconnect(),
  };
}
