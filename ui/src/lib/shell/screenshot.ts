// Screenshot automation drives actual elements and announces each state to the capture script.

import { commands } from "../api/bindings";

/** How long a state stays for its picture. */
const PAUSE = 2500;

export function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

/** Waits until `check` holds, at most `ms`. */
export async function until(check: () => boolean, ms = 15000): Promise<boolean> {
  const end = Date.now() + ms;
  while (!check()) {
    if (Date.now() > end) return false;
    await sleep(50);
  }
  return true;
}

/** Tells the script that `name` shows, and keeps it for the picture. */
export async function shoot(name: string) {
  // Let the last change paint first.
  await sleep(400);
  await commands.screenshotStep(name);
  await sleep(PAUSE);
}

/** Clicks the element `selector`, if there is one. */
export function click(selector: string): boolean {
  const element = document.querySelector<HTMLElement>(selector);
  element?.click();
  return element !== null;
}

/** Opens the row of the tree of tool window `tool` whose text is `text`. */
export async function openRow(tool: string, text: string): Promise<boolean> {
  const found = await until(() =>
    [...document.querySelectorAll(`[data-tool="${tool}"] [role="treeitem"]`)].some((r) => r.textContent?.includes(text)),
  );
  if (!found) return false;
  const row = [...document.querySelectorAll(`[data-tool="${tool}"] [role="treeitem"]`)].find((r) => r.textContent?.includes(text));
  if (row?.getAttribute("aria-expanded") === "false") row.querySelector<HTMLElement>(".tchev")?.click();
  return true;
}

/** Presses Escape on the focused element. */
export function escape() {
  (document.activeElement ?? document.body).dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
}

/** Presses the element `selector` and drags it to (`x`, `y`) in the window, without releasing: the drag preview
 *  shows. Escape ends it. */
export function dragTo(selector: string, x: number, y: number): boolean {
  const element = document.querySelector<HTMLElement>(selector);
  if (!element) return false;
  const box = element.getBoundingClientRect();
  // The moves hold the main button, as a real drag does.
  const at = (cx: number, cy: number) => ({ clientX: cx, clientY: cy, screenX: cx, screenY: cy, button: 0, buttons: 1, pointerId: 1, bubbles: true, cancelable: true });
  element.dispatchEvent(new PointerEvent("pointerdown", at(box.left + 4, box.top + 4)));
  window.dispatchEvent(new PointerEvent("pointermove", at(box.left + 20, box.top + 20)));
  window.dispatchEvent(new PointerEvent("pointermove", at(x, y)));
  return true;
}
