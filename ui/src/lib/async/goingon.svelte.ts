// What waits for an answer to then take the focus or open a menu or popup does so only where the user still is: a press
// of the pointer or a key anywhere in the window means that they went on.

import { MODIFIERS } from "../actions/action";
import { Requests, type Ticket } from "./requests";

/** Calls `ended` at each press of the pointer or a key, other than a modifier alone, anywhere in the window. The event
 *  under way now does not count. Returns the function that stops. */
export function onGoingOn(ended: () => void): () => void {
  const onkeydown = (event: KeyboardEvent) => {
    if (!MODIFIERS.has(event.key)) ended();
  };
  window.addEventListener("pointerdown", ended, true);
  window.addEventListener("keydown", onkeydown, true);
  return () => {
    window.removeEventListener("pointerdown", ended, true);
    window.removeEventListener("keydown", onkeydown, true);
  };
}

/** Runs `work` with a ticket of `requests` that also ends once the user goes on. */
export async function untilGoingOn<T>(work: (ticket: Ticket) => Promise<T>, requests = new Requests()): Promise<T> {
  const ticket = requests.next();
  // Only its own: a newer request of the owner may be under way by then.
  const stop = onGoingOn(() => ticket.current && requests.drop());
  try {
    return await work(ticket);
  } finally {
    stop();
  }
}

/** One thing on its way to the user, until it is there, given up, or they go on. */
export class OnItsWay<T> {
  #value: T | null = $state.raw(null);
  private stop: (() => void) | null = null;

  get value(): T | null {
    return this.#value;
  }

  set value(next: T | null) {
    this.stop?.();
    this.stop = next === null ? null : onGoingOn(() => (this.value = null));
    this.#value = next;
  }
}
