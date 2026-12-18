// The events of the core for this window, in order and without a gap. Tauri does not keep an event for a page that is
// not listening yet, and a window may miss one; the native side numbers the events of each window (`seq`). The
// stream listens first, then asks where the stream stands (`stream_state`): what the state holds is not applied again,
// and a missing number brings the state again.

import { getCurrentWebviewWindow, type WebviewWindow } from "@tauri-apps/api/webviewWindow";
import { commands, events, type CoreEvent, type CoreEventKind, type StreamState } from "./bindings";
import { call } from "./core";

/** Events the state of the core does not bring back: one the window received is applied even when a state that
 *  holds it came first. */
const NOTICES: ReadonlySet<CoreEventKind["type"]> = new Set(["EntriesFollowed", "AutoSaveFailed", "ExternallyChanged"]);

/** Where the events of the stream go. */
interface StreamHandlers {
  /** An event after the state the window has. */
  event(event: CoreEventKind): void;
  /** The state of the core up to the last event so far: at the start, and again after a missing event (`resync`);
   *  `null` if the core cannot say (then the events count from the next one). */
  state(state: StreamState | null, resync: boolean): void;
}

export class EventStream {
  /** The number of the last event applied; `null` while there is no state (then the next event counts from itself). */
  private last: number | null = null;
  /** The number of the last event handed on, so that none is handed on twice; events are handed on in the order of
   *  their numbers, a gap brings the state first. */
  private delivered = 0;
  /** Events that came while the state was asked for. */
  private waiting: CoreEvent[] | null = null;
  private unlisten: (() => void) | null = null;
  private stopped = false;

  constructor(private readonly handlers: StreamHandlers) {}

  /** Listens to the events of `window`, then takes the state; resolves when both are there. */
  async start(window: WebviewWindow = getCurrentWebviewWindow()): Promise<void> {
    this.waiting = [];
    const unlisten = await events.coreEvent(window).listen(({ payload }) => this.receive(payload));
    if (this.stopped) {
      unlisten();
      return;
    }
    this.unlisten = unlisten;
    await this.sync(false);
  }

  /** Stops listening; events after it go nowhere. */
  stop() {
    this.stopped = true;
    this.unlisten?.();
    this.unlisten = null;
    this.waiting = null;
  }

  private receive(event: CoreEvent) {
    if (this.stopped) return;
    if (this.waiting !== null) {
      this.waiting.push(event);
      return;
    }
    if (this.last !== null && event.seq <= this.last) return;
    if (this.last !== null && event.seq !== this.last + 1) {
      const message = `core events missed: expected ${this.last + 1}, got ${event.seq}`;
      void commands.logUiError({ message, source: "core-event", stack: null }).catch(() => {});
      this.waiting = [event];
      void this.sync(true);
      return;
    }
    this.last = event.seq;
    this.deliver(event);
  }

  private deliver(event: CoreEvent) {
    this.delivered = Math.max(this.delivered, event.seq);
    this.handlers.event(event.event);
  }

  /** Takes the state, then the events that came meanwhile: the newer ones, and the notices it holds, once each. */
  private async sync(resync: boolean) {
    let state: StreamState | null;
    try {
      state = await call(commands.streamState());
    } catch {
      state = null;
    }
    if (this.stopped) return;
    this.last = state?.seq ?? null;
    this.handlers.state(state, resync);
    const waiting = this.waiting ?? [];
    this.waiting = null;
    for (const event of waiting.sort((a, b) => a.seq - b.seq)) {
      if (this.last !== null && event.seq <= this.last) {
        if (NOTICES.has(event.event.type) && event.seq > this.delivered) this.deliver(event);
        continue;
      }
      this.receive(event);
    }
  }
}
