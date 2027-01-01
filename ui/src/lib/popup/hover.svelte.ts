// Window-wide reference hover and Ctrl/Cmd+click navigation.
// Targets use data-ref, data-doc, data-import + data-import-doc, data-ns + data-ns-doc,
// or data-problems. data-href resolves links; data-file opens absolute paths; data-click
// leaves plain-click opening to the owner. Hover opens after 380 ms and closes after
// 220 ms outside the popup. Ctrl/Cmd toggles the body's reference underline class.
// Inside data-popup, plain reference clicks replace the content, with Back history, and resting on a reference the
// pointer moved to shows what it stands for beside the popup; nothing opens from there (data-beside).
// data-popup-bounds limits placement to the surrounding group/tool.
// A popup, pinned or not, ends with its element: removed, or hidden with its tab.

import { Requests } from "../async/requests";
import { uiSettings } from "../settings.svelte";
import { shown, whileShown } from "../shell/shown";
import { rememberFocus } from "../shell/tabbable";
import { type Beside, Dwell, moved } from "./side.svelte";

/** The diagnostics at the element (`data-problems`) come with a target: the popup shows them above its content.
 */
export type HoverTarget = (
  | { type: "entity"; iri: string }
  | { type: "doc"; doc: number }
  | { type: "import"; doc: number; iri: string }
  | { type: "namespace"; doc: number; namespace: string }
  | { type: "problem" }
) & { problems?: string[] };

function reference(target: EventTarget | null): HTMLElement | null {
  if (!(target instanceof Element)) return null;
  return target.closest<HTMLElement>("[data-ref],[data-doc],[data-import],[data-ns],[data-href],[data-problems]");
}

function same(a: HoverTarget | null, b: HoverTarget): boolean {
  return a !== null && JSON.stringify(a) === JSON.stringify(b);
}

function targetOf(element: HTMLElement): HoverTarget | null {
  const base = referenceOf(element);
  const problems = element.dataset.problems?.split(" ").filter(Boolean);
  if (!problems || problems.length === 0) return base;
  return base ? { ...base, problems } : { type: "problem", problems };
}

function referenceOf(element: HTMLElement): HoverTarget | null {
  const { import: imported, importDoc, ns, nsDoc } = element.dataset;
  if (imported !== undefined && importDoc !== undefined) return { type: "import", doc: Number(importDoc), iri: imported };
  if (ns !== undefined && nsDoc !== undefined) return { type: "namespace", doc: Number(nsDoc), namespace: ns };
  if (element.dataset.doc !== undefined) {
    const doc = Number(element.dataset.doc);
    return Number.isFinite(doc) ? { type: "doc", doc } : null;
  }
  return element.dataset.ref ? { type: "entity", iri: element.dataset.ref } : null;
}

function popupOf(element: Element): HTMLElement | null {
  return element.closest<HTMLElement>("[data-popup]");
}

/** Whether `a` and `b` stand for the same thing, whatever problems it has. */
function sameThing(a: HoverTarget | null, b: HoverTarget): boolean {
  return a !== null && same({ ...a, problems: undefined }, { ...b, problems: undefined });
}

function followable(target: EventTarget | null): HTMLElement | null {
  if (!(target instanceof Element)) return null;
  return target.closest<HTMLElement>("[data-ref],[data-doc],[data-import],[data-ns],[data-href],[data-file]");
}

/** Whether the focus goes with the popup: it is in one, or nowhere. */
function focusLeft(): boolean {
  const active = document.activeElement;
  return active === null || active === document.body || popupOf(active) !== null;
}

export class Hover {
  target: HoverTarget | null = $state(null);
  rect: DOMRect | null = $state(null);
  /** The area the popup stays in (`data-popup-bounds`); `null`: the window. */
  bounds: DOMRect | null = $state(null);
  /** The targets shown before, for „‹ Back“. */
  history: HoverTarget[] = $state([]);
  /** For each of `history`, whether its reference opened with a plain click. */
  private clicks: boolean[] = [];
  /** The popup showed something else before: the new content takes the place of the old once it is there. */
  swapped = $state(false);
  /** What stands beside the popup for the reference or the quick fix in it that the pointer or the keyboard is on. */
  readonly beside = new Dwell<Beside>();
  /** The reference opens with a plain click (`data-click`): „Click to Open“. */
  click = $state(false);
  /** The popup stays until Esc or a click elsewhere (F2, Alt+Enter, a click in the problem area). */
  pinned = $state(false);
  /** Counts the pinnings: another one may keep the element and its problems and still asks for something else. */
  pinnings = $state(0);
  /** „Problem 2 of 7“ while F2 walks the problems. */
  position: { n: number; of: number } | null = $state(null);
  /** The popup was pinned with a key. */
  keyed = $state(false);
  /** The last press in the window was one of a key. */
  private byKey = false;
  ctrl = $state(false);
  /** The element whose popup shows. */
  element: HTMLElement | null = $state.raw(null);
  /** A bulb or a scroll bar mark positions the popup; its contents still belong to the marked text. */
  private origin: HTMLElement | null = null;

  atOrigin(at: Element): boolean {
    return this.pinned && !!this.origin?.contains(at);
  }
  /** The element the pointer rests on while its popup is still to open (timer or link resolution). */
  private waiting: HTMLElement | null = null;
  /** Link resolutions of the hover, and of clicks in the popup; both end with `detach`. */
  private resolutions = new Requests();
  private swaps = new Requests();
  private openTimer: ReturnType<typeof setTimeout> | null = null;
  private closeTimer: ReturnType<typeof setTimeout> | null = null;
  private inPopup = false;
  /** The reference the pointer moved on last. */
  private pointed: HTMLElement | null = null;
  private detach: (() => void) | null = null;
  /** Gives the focus back to what had it when the popup was pinned, which took it. */
  private giveBack: (() => void) | null = null;
  /** Stops watching the element of the popup shown. */
  private unwatch: (() => void) | null = null;

  private open: (target: HoverTarget) => void;
  private link: ((href: string) => void) | null;
  private file: ((path: string) => void) | null;
  private resolve: ((href: string) => Promise<HoverTarget | null>) | null;

  constructor(
    open: (target: HoverTarget) => void,
    link: ((href: string) => void) | null = null,
    file: ((path: string) => void) | null = null,
    resolve: ((href: string) => Promise<HoverTarget | null>) | null = null,
  ) {
    this.open = open;
    this.link = link;
    this.file = file;
    this.resolve = resolve;
  }

  /** Listens on `doc`; returns the function that stops. */
  attach(doc: Document): () => void {
    this.resolutions = new Requests();
    this.swaps = new Requests();
    const over = (event: Event) => {
      const element = reference(event.target);
      if (element) this.over(element);
    };
    // Not when it came under the pointer: a popup scrolls to what the keyboard chose in it.
    const move = (event: PointerEvent) => {
      // Asked for every event, so that it knows where the pointer was.
      if (!moved(event)) return;
      const element = reference(event.target);
      if (element === this.pointed) return;
      this.pointed = element;
      if (element && popupOf(element)) this.preview(element, false);
    };
    const out = (event: Event) => {
      const element = reference(event.target);
      const to = reference((event as PointerEvent).relatedTarget);
      if (!element || element === to) return;
      this.pointed = null;
      if (popupOf(element) && !element.closest("[data-beside]")) this.beside.leaving(element);
      this.out();
    };
    const click = (event: MouseEvent) => {
      if (!(event.ctrlKey || event.metaKey)) {
        this.clickInPopup(event);
        return;
      }
      const element = followable(event.target);
      const file = element?.dataset.file;
      if (file !== undefined && this.file) {
        event.preventDefault();
        event.stopPropagation();
        this.hide();
        this.file(file);
        return;
      }
      const href = element?.dataset.href;
      if (href !== undefined && this.link) {
        event.preventDefault();
        event.stopPropagation();
        this.hide();
        this.link(href);
        return;
      }
      const target = element ? targetOf(element) : null;
      if (target) {
        event.preventDefault();
        event.stopPropagation();
        this.hide();
        this.open(target);
      }
    };
    const key = (event: KeyboardEvent) => {
      if (event.type === "keydown") this.byKey = true;
      this.setCtrl(event.ctrlKey || event.metaKey, doc);
    };
    const press = () => (this.byKey = false);
    const focus = (event: FocusEvent) => {
      const at = event.target;
      if (!(at instanceof HTMLElement) || !popupOf(at) || at === this.beside.row) return;
      this.beside.leave();
      if (this.byKey && reference(at) === at) this.preview(at, true);
    };
    const blur = () => this.setCtrl(false, doc);
    doc.addEventListener("pointerover", over);
    doc.addEventListener("pointermove", move);
    doc.addEventListener("pointerout", out);
    doc.addEventListener("click", click, true);
    doc.addEventListener("pointerdown", press, true);
    doc.addEventListener("focusin", focus);
    // Before the key is handled, which may pin a popup.
    doc.addEventListener("keydown", key, true);
    doc.addEventListener("keyup", key);
    doc.defaultView?.addEventListener("blur", blur);
    this.detach = () => {
      doc.removeEventListener("pointerover", over);
      doc.removeEventListener("pointermove", move);
      doc.removeEventListener("pointerout", out);
      doc.removeEventListener("click", click, true);
      doc.removeEventListener("pointerdown", press, true);
      doc.removeEventListener("focusin", focus);
      doc.removeEventListener("keydown", key, true);
      doc.removeEventListener("keyup", key);
      doc.defaultView?.removeEventListener("blur", blur);
      // Nothing of the hover outlives it: no popup, no Ctrl underline, no late answer.
      this.resolutions.end();
      this.swaps.end();
      this.hide();
      this.setCtrl(false, doc);
    };
    return this.detach;
  }

  private setCtrl(on: boolean, doc: Document) {
    if (this.ctrl === on) return;
    this.ctrl = on;
    doc.body.classList.toggle("ctrl", on);
  }

  /** Nothing is on its way any more: no timer, no element waiting, no link being resolved. */
  private clear() {
    if (this.openTimer) clearTimeout(this.openTimer);
    if (this.closeTimer) clearTimeout(this.closeTimer);
    this.openTimer = null;
    this.closeTimer = null;
    this.waiting = null;
    this.resolutions.drop();
  }

  /** A plain click: on a reference in a popup it shows that reference's popup in place. Files and links
   *  that lead nowhere in the project do not swap; references that open with a plain click (`data-click`) open. */
  private clickInPopup(event: MouseEvent) {
    const element = followable(event.target);
    const popup = element ? popupOf(element) : null;
    if (!element || !popup || element.dataset.file !== undefined || element.dataset.click !== undefined) return;
    const target = targetOf(element);
    if (target) {
      event.preventDefault();
      event.stopPropagation();
      this.swap(target);
      return;
    }
    const href = element.dataset.href;
    if (href === undefined || !this.resolve) return;
    event.preventDefault();
    this.swaps.drop();
    const ticket = this.swaps.next();
    void this.resolve(href)
      .then((found) => {
        if (found && ticket.current && popup.isConnected) this.swap(found);
      })
      .catch(() => {});
  }

  /** What the reference `element` of the popup stands for shows beside it, at once for the keyboard: nothing for what
   *  the popup shows itself, and nothing from the preview. */
  private preview(element: HTMLElement, keyboard: boolean) {
    if (element.closest("[data-beside]") || element.classList.contains("pop-self")) return;
    const own = (target: HoverTarget | null) => (target && !sameThing(this.target, target) ? target : null);
    /** The preview instead of the tooltip. */
    const instead = () => {
      element.removeAttribute("title");
      element.removeAttribute("data-tip");
    };
    const target = own(referenceOf(element));
    const { href } = element.dataset;
    const { resolve } = this;
    if (target) instead();
    else if (href === undefined || !resolve || referenceOf(element)) return;
    const lookUp = async () => {
      const other = own((await resolve?.(href ?? "")) ?? null);
      if (other) instead();
      return other;
    };
    const found = target ?? lookUp;
    if (keyboard) this.beside.focus(found, element);
    else this.beside.over(found, element);
  }

  /** Shows `target` in the popup in place of what it shows. A link clicked in the popup before and still being resolved
   *  no longer counts. */
  swap(target: HoverTarget) {
    this.swaps.drop();
    this.beside.leave();
    if (!this.target || same(this.target, target)) return;
    this.swapped = true;
    this.history = [...this.history, this.target];
    this.clicks = [...this.clicks, this.click];
    this.target = target;
    this.click = false;
  }

  /** „‹ Back“: the target shown before, with its click hint; a link clicked in the popup and still being resolved
   *  no longer counts. */
  back() {
    this.swaps.drop();
    this.beside.leave();
    const previous = this.history.at(-1);
    if (!previous) return;
    this.history = this.history.slice(0, -1);
    this.click = this.clicks.at(-1) ?? false;
    this.clicks = this.clicks.slice(0, -1);
    this.target = previous;
  }

  /** The pointer is over the reference `element`. */
  over(element: HTMLElement) {
    if (this.closeTimer) {
      clearTimeout(this.closeTimer);
      this.closeTimer = null;
    }
    // References in a popup show beside it, and nothing replaces a pinned popup.
    if (popupOf(element) || this.pinned) return;
    // Its popup shows, or is on its way.
    if (element === this.element || element === this.waiting) return;
    if (this.openTimer) clearTimeout(this.openTimer);
    this.resolutions.drop();
    // Without the user's settings no popup opens on hover.
    const delay = uiSettings.current?.hoverOpenMs;
    if (delay === undefined) return;
    this.waiting = element;
    this.openTimer = setTimeout(() => {
      this.openTimer = null;
      const target = targetOf(element);
      if (target) {
        this.waiting = null;
        this.show(element, target);
        return;
      }
      const href = element.dataset.href;
      if (href === undefined || !this.resolve) {
        this.waiting = null;
        return;
      }
      const ticket = this.resolutions.next();
      void this.resolve(href)
        .then((found) => {
          if (!ticket.current || this.pinned) return;
          // A web link: a popup of another reference still open closes as when the pointer leaves it. The link stays
          // the element waited on, so moving within it asks nothing again until it is left.
          if (!found) {
            if (this.target) this.scheduleClose();
            return;
          }
          this.waiting = null;
          // The popup instead of the tooltip with the address, once it shows.
          if (!this.show(element, found)) return;
          element.removeAttribute("title");
          element.removeAttribute("data-tip");
        })
        .catch(() => {
          // As a link without a target in the project; a newer hover has its own answer.
          if (ticket.current && !this.pinned && this.target) this.scheduleClose();
        });
    }, delay);
  }

  /** Pins the popup of what `element` stands for (its reference and its problems, `ids`: only these problems), until Esc
   *  or a click elsewhere. */
  pinElement(element: HTMLElement, ids: string[] | null, position: { n: number; of: number } | null = null, origin?: HTMLElement) {
    const target: HoverTarget | null = ids ? { type: "problem", problems: ids } : targetOf(element);
    if (target) this.pin(element, target, position, origin);
  }

  /** Shows `target` at `element` and keeps it until Esc or a click elsewhere. */
  pin(element: HTMLElement, target: HoverTarget, position: { n: number; of: number } | null = null, origin?: HTMLElement) {
    this.clear();
    this.origin = origin ?? null;
    this.element = element;
    this.target = null;
    if (!this.show(element, target)) return;
    // From the popup itself to the next problem: the focus still belongs where it came from.
    if (!this.giveBack || !focusLeft()) this.giveBack = rememberFocus();
    this.pinned = true;
    this.pinnings++;
    this.keyed = this.byKey;
    this.position = position;
  }

  /** Shows the popup of `target` at `element` at once, as from a menu; it closes when the pointer is elsewhere, also
   *  when it replaces a pinned one. */
  showAt(element: HTMLElement, target: HoverTarget) {
    this.clear();
    this.origin = null;
    this.giveBack = null;
    this.pinned = false;
    this.position = null;
    this.element = element;
    this.show(element, target);
  }

  /** Shows the popup of `target` at `element`; a reference to what the popup already shows (its name, its IRI) leaves
   *  it where it is. `false` if `element` is gone or hidden (with its tab) by then: nothing opens. */
  private show(element: HTMLElement, target: HoverTarget): boolean {
    if (!shown(element)) return false;
    // The popup now belongs to `element`, also when it shows the same target already, and says what a click on it
    // does.
    this.element = element;
    this.unwatch?.();
    this.unwatch = whileShown(element, () => this.hide());
    this.click = element.dataset.click !== undefined;
    if (same(this.target, target)) return true;
    this.beside.leave();
    this.target = target;
    this.measure(element);
    this.history = [];
    this.clicks = [];
    this.swapped = false;
    return true;
  }

  private measure(element: HTMLElement) {
    this.rect = (this.origin?.isConnected ? this.origin : element).getBoundingClientRect();
    this.bounds = element.closest("[data-popup-bounds]")?.getBoundingClientRect() ?? null;
  }

  /** The window has another size: the element stands elsewhere. */
  resized() {
    if (this.element && this.target) this.measure(this.element);
  }

  /** A press in the popup may take the focus there: it goes back when the popup closes, pinned or not. */
  pressed() {
    if (!this.giveBack && !focusLeft()) this.giveBack = rememberFocus();
  }

  /** The pointer left the reference. */
  out() {
    if (this.openTimer) {
      clearTimeout(this.openTimer);
      this.openTimer = null;
    }
    // Coming back starts the wait anew.
    this.waiting = null;
    this.resolutions.drop();
    this.scheduleClose();
  }

  private scheduleClose() {
    if (this.closeTimer) clearTimeout(this.closeTimer);
    // Without the user's settings no popup opened on hover.
    const delay = uiSettings.current?.hoverCloseMs;
    if (this.pinned || delay === undefined) return;
    this.closeTimer = setTimeout(() => {
      this.closeTimer = null;
      if (!this.inPopup) this.hide();
    }, delay);
  }

  /** The pointer entered the popup: it stays open. */
  enterPopup() {
    this.inPopup = true;
    if (this.closeTimer) {
      clearTimeout(this.closeTimer);
      this.closeTimer = null;
    }
  }

  /** The pointer left the popup. */
  leavePopup() {
    this.inPopup = false;
    this.scheduleClose();
  }

  hide() {
    this.clear();
    this.swaps.drop();
    this.beside.leave();
    this.unwatch?.();
    this.unwatch = null;
    this.element = null;
    this.origin = null;
    this.target = null;
    this.rect = null;
    this.bounds = null;
    this.history = [];
    this.clicks = [];
    this.swapped = false;
    this.inPopup = false;
    this.pinned = false;
    this.position = null;
    const { giveBack } = this;
    this.giveBack = null;
    if (giveBack && focusLeft()) giveBack();
  }
}
