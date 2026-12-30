// The light bulb at the selected row: it shows where the core offers a fix for a problem of the row, of any severity,
// and leads to the same choices as Show Quick Fixes. Views, the Problems tool window and the editors share it.

import { commands, type Diagnostic } from "../api/bindings";
import { call } from "../api/core";
import { Requests } from "../async/requests";
import { icons } from "../icons";

/** How long a row stays selected before its fixes are asked for: moving over rows asks for none. */
const SETTLE_MS = 100;

/** The problems of a row, one of which has a fix. */
export interface Bulb {
  ids: string[];
  /** An error can be fixed. */
  error: boolean;
}

/** The bulb of the row with the problems `found`; `null` without a fix. */
export function bulbOf(found: Diagnostic[]): Bulb | null {
  const fixable = found.filter((d) => d.fixes.length > 0);
  return fixable.length === 0 ? null : { ids: found.map((d) => d.id), error: fixable.some((d) => d.severity === "Error") };
}

/** The class of the bulb and its sign: filled for an error, so that not the color alone tells it. */
export const bulbClass = (error: boolean) => ["fix-bulb", ...(error ? ["error"] : [])].join(" ");
export const bulbSign = (error: boolean) => (error ? icons.lightbulbFill : icons.lightbulb);

/** Looks up the bulb of one row after another. */
export class BulbLookup {
  private readonly requests = new Requests();
  private timer: ReturnType<typeof setTimeout> | undefined;

  /** `set` takes the bulb of the row asked for last. */
  constructor(private readonly set: (bulb: Bulb | null) => void) {}

  /** Asks for the fixes of the problems `ids` names once the row has settled. */
  look(ids: () => string[]) {
    clearTimeout(this.timer);
    const ticket = this.requests.next();
    this.timer = setTimeout(() => {
      const wanted = ids();
      if (wanted.length === 0) return this.set(null);
      // Nobody asked for anything: a failure shows no bulb and says nothing.
      void call(commands.diagnosticsById(wanted)).then(
        (found) => ticket.current && this.set(bulbOf(found)),
        () => ticket.current && this.set(null),
      );
    }, SETTLE_MS);
  }

  end() {
    clearTimeout(this.timer);
    this.requests.end();
  }
}
