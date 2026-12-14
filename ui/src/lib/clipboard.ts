// The one way text goes to the clipboard.

/** Puts `text` on the clipboard and returns whether it is there. If not (no clipboard, permission denied), `fail` gets
 *  the error. */
export async function copyText(text: string, fail: (err: unknown) => void): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch (err) {
    fail(err);
    return false;
  }
}
