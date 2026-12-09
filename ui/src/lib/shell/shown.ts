/** Whether `element` is in the page and shown: not removed, not below `hidden` or otherwise not rendered (where the
 *  browser can tell). An element without a box of its own (`display: contents`) is shown as long as its parent is. */
export function shown(element: Element): boolean {
  if (!element.isConnected) return false;
  if (typeof element.checkVisibility !== "function") return !element.closest("[hidden]");
  if (element.checkVisibility()) return true;
  const parent = element.parentElement;
  return parent !== null && getComputedStyle(element).display === "contents" && shown(parent);
}

/** Calls `gone` once `element` is no longer shown (removed, or hidden with its tab or section): what stands at it,
 *  such as a popup, ends with it. Returns the function that stops watching. Only changes at the element or above it
 *  are looked at. */
export function whileShown(element: Element, gone: () => void): () => void {
  if (typeof MutationObserver !== "function") return () => {};
  const observer = new MutationObserver((records) => {
    const above = records.some((record) =>
      record.type === "attributes"
        ? record.target.contains(element)
        : [...record.removedNodes].some((node) => node.contains(element)),
    );
    if (!above || shown(element)) return;
    observer.disconnect();
    gone();
  });
  observer.observe(element.ownerDocument.documentElement, {
    subtree: true,
    childList: true,
    attributes: true,
    attributeFilter: ["hidden", "class", "style"],
  });
  return () => observer.disconnect();
}
