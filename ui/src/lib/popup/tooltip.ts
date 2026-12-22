// Tooltips of our own: every tooltip of the app looks the same, in the color of the popups, with round
// corners and without a frame. The WebView draws `title` attributes in the system's style, so the tooltip takes the
// text from the `title` of the element under the pointer (moving it to `data-tip`, which the WebView ignores) and
// shows it after a short delay. A line break in the text starts a new line.

import { uiSettings } from "../settings.svelte";
import { shown, whileShown } from "../shell/shown";

/** Moving on to another element within this time after a tooltip hid shows the next one at once, in ms. */
const SWITCH_MS = 300;
/** The distance between the element and its tooltip, and to the window's edges, in px. */
const GAP = 6;

/** The element whose tooltip the pointer at `target` asks for: the nearest with a `title` or a `data-tip`. Its
 *  `title` moves to `data-tip`. */
export function tipOwner(target: EventTarget | null): HTMLElement | SVGElement | null {
  const start = target instanceof Element ? target : null;
  const owner = start?.closest<HTMLElement | SVGElement>("[title], [data-tip]") ?? null;
  if (owner === null) return null;
  const title = owner.getAttribute("title");
  if (title !== null) {
    owner.removeAttribute("title");
    if (title === "") owner.removeAttribute("data-tip");
    else owner.setAttribute("data-tip", title);
  }
  return owner.getAttribute("data-tip") ? owner : null;
}

/** Where a tooltip `size` big goes for an element at `anchor` with the pointer at `x`: below it, or above it when
 *  there is no room below; always inside `view`. */
export function tipPlace(
  anchor: { left: number; top: number; bottom: number },
  size: { width: number; height: number },
  x: number,
  view: { width: number; height: number },
): { left: number; top: number } {
  const below = anchor.bottom + GAP;
  const top = below + size.height + GAP <= view.height ? below : Math.max(GAP, anchor.top - GAP - size.height);
  const left = Math.max(GAP, Math.min(x - 8, view.width - GAP - size.width));
  return { left, top };
}

/** Shows the tooltips in `doc`; once per page. */
export function installTooltips(doc: Document = document) {
  const tip = doc.createElement("div");
  tip.className = "tip";
  tip.setAttribute("role", "tooltip");
  tip.hidden = true;
  doc.body.append(tip);

  let owner: Element | null = null;
  let timer = 0;
  let hiddenAt = Number.NEGATIVE_INFINITY;
  let pointer = 0;
  /** Stops watching the owner of the tooltip shown: it hides with its owner. */
  let unwatch: (() => void) | null = null;
  // A title set anew while the pointer is on its element (e.g. „Copied“, „Expand“ → „Collapse“ after a click) moves
  // at once, so the WebView never shows its own; the tooltip shown takes the new text, and goes when its owner has
  // none any more. A text that can go away is given as `data-tip` itself: a renderer that once set `title` does not
  // know it moved and cannot take it back.
  const retitled =
    typeof MutationObserver === "function"
      ? new MutationObserver((records) => {
          for (const record of records) {
            if (record.target instanceof Element && record.target.hasAttribute("title")) tipOwner(record.target);
          }
          if (!owner || tip.hidden) return;
          const text = owner.getAttribute("data-tip");
          if (text) tip.textContent = text;
          else hide();
        })
      : null;
  retitled?.observe(doc.documentElement, { attributes: true, attributeFilter: ["title", "data-tip"], subtree: true });

  function show() {
    timer = 0;
    // Gone or hidden while the tooltip waited (its tab or section hidden): it does not show.
    if (!owner || !shown(owner)) {
      hide();
      return;
    }
    // Taken away meanwhile: a link that shows a context popup instead.
    const text = owner.getAttribute("data-tip");
    if (!text) return;
    tip.textContent = text;
    tip.hidden = false;
    unwatch?.();
    unwatch = whileShown(owner, hide);
    const rect = owner.getBoundingClientRect();
    const view = doc.defaultView;
    const place = tipPlace(rect, { width: tip.offsetWidth, height: tip.offsetHeight }, pointer, {
      width: view?.innerWidth ?? 0,
      height: view?.innerHeight ?? 0,
    });
    tip.style.left = `${place.left}px`;
    tip.style.top = `${place.top}px`;
  }

  function hide() {
    unwatch?.();
    unwatch = null;
    if (timer !== 0) clearTimeout(timer);
    timer = 0;
    if (!tip.hidden) hiddenAt = performance.now();
    tip.hidden = true;
    owner = null;
  }

  doc.addEventListener(
    "pointerover",
    (event) => {
      const next = tipOwner(event.target);
      if (next === owner) return;
      const quick = !tip.hidden || performance.now() - hiddenAt < SWITCH_MS;
      hide();
      if (next === null) return;
      owner = next;
      pointer = event.clientX;
      // Without the user's settings no tooltip shows.
      const delay = uiSettings.current?.tooltipMs;
      if (delay === undefined) return;
      if (quick) show();
      else timer = window.setTimeout(show, delay);
    },
    true,
  );
  doc.addEventListener(
    "pointermove",
    (event) => {
      if (timer !== 0) pointer = event.clientX;
    },
    { capture: true, passive: true },
  );
  doc.addEventListener(
    "pointerout",
    (event) => {
      if (owner && !owner.contains(event.relatedTarget as Node | null)) hide();
    },
    true,
  );
  for (const type of ["pointerdown", "wheel", "keydown"]) {
    doc.addEventListener(
      type,
      () => {
        hide();
        // Pressed, the tooltip stays away until the pointer moves to another element.
        hiddenAt = Number.NEGATIVE_INFINITY;
      },
      { capture: true, passive: true },
    );
  }
  doc.defaultView?.addEventListener("blur", hide);
}
