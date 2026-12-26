// Which letter a shortcut key means, whether a key belongs to an input method, which one is Tab, and which keys ask for
// the context menu.

/** Whether `event` is part of an input method's composition (also the Enter that confirms it, which some systems
 *  report only as key code 229): the composition's, never a command's. */
export function composing(event: KeyboardEvent): boolean {
  return event.isComposing || event.keyCode === 229;
}

/** Whether `event` is of the Tab key, with whatever modifiers: WebKitGTK gives it no name (`Unidentified`) with Shift,
 *  only its place. */
export function tabKey(event: Pick<KeyboardEvent, "key" | "code">): boolean {
  return event.key === "Tab" || (event.key === "Unidentified" && event.code === "Tab");
}

/** Whether `event` asks for the context menu of what has the focus. Whoever answers prevents the default: some systems
 *  send `contextmenu` for these keys as well, others never. */
export function menuKey(event: Pick<KeyboardEvent, "key" | "shiftKey">): boolean {
  return (event.key === "F10" && event.shiftKey) || event.key === "ContextMenu";
}

/**
 * The letter of a shortcut key, in lower case: the letter the key types if it is a Latin one, whatever its case
 * (Shift, Caps Lock) and wherever the layout puts it (AZERTY); else the letter at its place (`event.code`), for
 * layouts without Latin letters and characters typed with Alt (macOS Option). `null` for keys without a letter, and
 * while a character is typed: with AltGr (Ctrl+Alt on Windows, e.g. „€“) or in an input method.
 */
export function shortcutLetter(event: KeyboardEvent): string | null {
  if (composing(event) || event.getModifierState?.("AltGraph")) return null;
  if (/^[a-z]$/i.test(event.key)) return event.key.toLowerCase();
  const place = /^Key([A-Z])$/.exec(event.code);
  return place ? place[1].toLowerCase() : null;
}
