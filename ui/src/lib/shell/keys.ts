// Which letter a shortcut key means, whether a key belongs to an input method or types a character by its number, which
// one is Tab, which is Enter alone, and which keys ask for the context menu.

/** Whether `event` is part of an input method's composition (also the Enter that confirms it, which some systems
 *  report only as key code 229): the composition's, never a command's. */
export function composing(event: KeyboardEvent): boolean {
  return event.isComposing || event.keyCode === 229;
}

/** Whether `event` is Alt with a digit of the keypad, which types a character by its number on Windows (Alt+0150 „–“): no
 *  command's, whatever the key is called without Num Lock. */
export function byNumber(event: Pick<KeyboardEvent, "altKey" | "code">): boolean {
  return event.altKey && /^Numpad[0-9]$/.test(event.code);
}

/** For the capture phase around a text editor with keys of its own: a digit that types a character by its number passes
 *  the editor by, so that the browser types it. */
export function leaveNumbers(event: KeyboardEvent) {
  if (byNumber(event)) event.stopPropagation();
}

/** Whether `event` is of the Tab key, with whatever modifiers: WebKitGTK gives it no name (`Unidentified`) with Shift,
 *  only its place. */
export function tabKey(event: Pick<KeyboardEvent, "key" | "code">): boolean {
  return event.key === "Tab" || (event.key === "Unidentified" && event.code === "Tab");
}

/** Whether `event` is Enter alone, which runs what is chosen. With another key it is an action of its own (Alt+Enter
 *  shows quick fixes), never this. */
export function plainEnter(event: Pick<KeyboardEvent, "key" | "altKey" | "ctrlKey" | "metaKey" | "shiftKey">): boolean {
  return event.key === "Enter" && !event.altKey && !event.ctrlKey && !event.metaKey && !event.shiftKey;
}

/** Whether `event` asks for the context menu of what has the focus. Whoever answers prevents the default, as a system may
 *  send `contextmenu` for these keys as well. */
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
