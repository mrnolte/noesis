// Which letter a shortcut key means, and whether a key belongs to an input method.

/** Whether `event` is part of an input method's composition (also the Enter that confirms it, which some systems
 *  report only as key code 229): the composition's, never a command's. */
export function composing(event: KeyboardEvent): boolean {
  return event.isComposing || event.keyCode === 229;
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
