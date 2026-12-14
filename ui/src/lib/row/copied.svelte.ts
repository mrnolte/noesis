// The ✓ of a copy button: it shows for a moment after a copy that worked.

import { copyText } from "../clipboard";

/** How long the ✓ shows. */
const SHOWN_MS = 1200;

/** Whether a copy button shows its ✓. The newest copy decides; `stop` when the button goes. */
export class CopiedMark {
  shown = $state(false);
  private timer: ReturnType<typeof setTimeout> | undefined;
  /** Counts copies and stops: a copy that is no longer the newest when it ends changes nothing. */
  private turn = 0;

  /** Copies `text`; the ✓ shows only if it is on the clipboard. A failure stays silent: no ✓ says enough. */
  async copy(text: string): Promise<void> {
    const turn = this.end();
    const copied = await copyText(text, () => {});
    if (turn !== this.turn) return;
    this.shown = copied;
    if (copied) this.timer = setTimeout(() => (this.shown = false), SHOWN_MS);
  }

  stop(): void {
    this.end();
  }

  /** Ends what shows and what is under way; the number of the next turn. */
  private end(): number {
    clearTimeout(this.timer);
    this.timer = undefined;
    this.shown = false;
    return ++this.turn;
  }
}
