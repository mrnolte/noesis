// Which letter a shortcut key means.

/**
 * The letter of a shortcut key, in lower case: the letter the key types if it is a Latin one, whatever its case
 * (Shift, Caps Lock) and wherever the layout puts it (AZERTY); else the letter at its place (`event.code`), for
 * layouts without Latin letters and characters typed with Alt (macOS Option). `null` for keys without a letter, and
 * while a character is typed: with AltGr (Ctrl+Alt on Windows, e.g. „€“) or in an input method.
 */
export function shortcutLetter(event: KeyboardEvent): string | null {
  if (event.isComposing || event.getModifierState?.("AltGraph")) return null;
  if (/^[a-z]$/i.test(event.key)) return event.key.toLowerCase();
  const place = /^Key([A-Z])$/.exec(event.code);
  return place ? place[1].toLowerCase() : null;
}
