import { tabKey } from "./keys";
import { rememberFocus, tabbable } from "./tabbable";

interface Layer {
  box: HTMLElement;
  backdrop: HTMLElement | undefined;
  focus: () => void;
}

const layers: Layer[] = [];
let restoreBackground = () => {};

// An earlier answer must not unlock a later close check or tab transfer.
let holds = 0;
let wasInert = false;

/** Keep the input being confirmed unchanged until the other windows have answered. */
export async function holdPage<T>(send: () => Promise<T>): Promise<T> {
  if (holds++ === 0) {
    wasInert = document.body.hasAttribute("inert");
    document.body.setAttribute("inert", "");
  }
  try {
    return await send();
  } finally {
    if (--holds === 0 && !wasInert) document.body.removeAttribute("inert");
  }
}

/** Whether the window's keyboard belongs to a modal. */
export function modalOpen(): boolean {
  return layers.length > 0;
}

/** Only the top dialog and its backdrop stay active. Refreshing the background also covers
 *  dialogs whose elements were inserted in the same render pass. */
export function pushModal(box: HTMLElement, backdrop: HTMLElement | undefined, focus: () => void): () => void {
  const before = document.activeElement;
  const giveBack = rememberFocus();
  const layer = { box, backdrop, focus };
  layers.push(layer);
  activate();
  if (!box.contains(document.activeElement)) focus();
  return () => {
    const index = layers.indexOf(layer);
    if (index < 0) return;
    const wasTop = index === layers.length - 1;
    layers.splice(index, 1);
    activate();
    if (!wasTop) return;
    const top = layers.at(-1);
    queueMicrotask(() => {
      if (layers.at(-1) !== top) return;
      const current = document.activeElement;
      if (top && top.box.contains(current)) return;
      if ((!top || top.box.contains(before)) && (current === null || current === document.body || box.contains(current))) giveBack();
      if (top && !top.box.contains(document.activeElement)) top.focus();
    });
  };
}

function activate() {
  restoreBackground();
  const top = layers.at(-1);
  const made: Element[] = [];
  for (let node: Element | null = top?.box ?? null; node && node !== document.body; node = node.parentElement) {
    for (const sibling of node.parentElement?.children ?? []) {
      if (sibling === node || sibling === top?.backdrop || sibling.hasAttribute("data-over-modal") || sibling.hasAttribute("inert")) continue;
      sibling.setAttribute("inert", "");
      made.push(sibling);
    }
  }
  restoreBackground = () => {
    for (const element of made) element.removeAttribute("inert");
  };
}

/** Tab and Shift+Tab at the last or first element of `box` go round to the other end; `true` if it moved the focus. */
export function trapTab(box: HTMLElement, event: KeyboardEvent): boolean {
  if (!tabKey(event)) return false;
  const list = tabbable(box);
  if (list.length === 0) {
    event.preventDefault();
    return true;
  }
  const active = document.activeElement;
  const first = list[0];
  const last = list[list.length - 1];
  if (event.shiftKey && (active === first || active === box || !box.contains(active))) {
    event.preventDefault();
    last.focus();
    return true;
  }
  if (!event.shiftKey && (active === last || !box.contains(active))) {
    event.preventDefault();
    first.focus();
    return true;
  }
  return false;
}
