// The ✓ of a copy button: it shows for a moment after a copy that worked.

import { Requests } from "../async/requests";
import { copyText } from "../clipboard";

/** How long the ✓ shows. */
const SHOWN_MS = 1200;

/** Whether a copy button shows its ✓. The newest copy decides; `stop` when the button goes. */
export class CopiedMark {
  shown = $state(false);
  private timer: ReturnType<typeof setTimeout> | undefined;
  /** A copy that is no longer the newest when it ends, or was stopped, changes nothing. */
  private copies = new Requests();

  /** Copies `text`; the ✓ shows only if it is on the clipboard. A failure stays silent: no ✓ says enough. */
  async copy(text: string): Promise<void> {
    this.hide();
    const ticket = this.copies.next();
    const copied = await copyText(text, () => {});
    if (!ticket.current) return;
    this.shown = copied;
    if (copied) this.timer = setTimeout(() => (this.shown = false), SHOWN_MS);
  }

  stop(): void {
    this.hide();
    this.copies.drop();
  }

  private hide(): void {
    clearTimeout(this.timer);
    this.timer = undefined;
    this.shown = false;
  }
}
