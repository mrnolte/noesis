// A page sends categories and positions only. Error messages, arbitrary objects and stacks may contain file text.

import { commands, type UiError, type UiFault, type UiSource } from "../api/bindings";
import { CoreError } from "../api/core";

/** Sends one event to the native log. */
export type Report = (error: UiError) => Promise<void>;

function coordinate(n: number): number {
  return Number.isInteger(n) && n >= 0 && n <= 0xffffffff ? n : 0;
}

/** Nothing from a thrown value is a trusted name, not even Error.name or a stack's first line. */
export function describe(reason: unknown): { kind: UiFault; line: number; column: number } {
  const unknown = { kind: "Unknown", line: 0, column: 0 } as const;
  try {
    if (reason instanceof DOMException && reason.name === "TimeoutError") return { ...unknown, kind: "Timeout" };
    if (!(reason instanceof Error)) return unknown;
    const kind = reason instanceof TypeError ? "TypeError" : reason instanceof ReferenceError ? "ReferenceError"
      : reason instanceof SyntaxError ? "SyntaxError" : reason instanceof RangeError ? "RangeError"
      : "Error";
    const stack = reason.stack;
    const at = typeof stack === "string" && /(?:^|\n)(?:\s*at |[^\n]*@)[^\n]*?:(\d+):(\d+)\)?\r?$/m.exec(stack);
    return { kind, line: at ? coordinate(Number(at[1])) : 0, column: at ? coordinate(Number(at[2])) : 0 };
  } catch {
    // A proxy or a getter can throw while the page is already reporting an error.
    return unknown;
  }
}

/** A broken bridge must not cause another unhandled rejection. */
export function sendLog(error: UiError, report: Report = commands.logUiError): void {
  try {
    report(error).catch(() => {});
  } catch {
    // A bridge can also throw before returning a promise.
  }
}

/** Errors returned through the API already have an entry at their boundary. */
export function logError(reason: unknown, source: UiSource, report: Report = commands.logUiError, event?: ErrorEvent): void {
  try {
    if (reason instanceof CoreError) return;
  } catch {
    // A thrown proxy may refuse a prototype lookup.
  }
  const { kind, line, column } = describe(reason);
  sendLog({ type: "Fault", source, kind, line: coordinate(event?.lineno || line), column: coordinate(event?.colno || column) }, report);
}

/** Installs the handlers for the lifetime of a page. */
export function reportErrors(target: Window = window, report: Report = commands.logUiError): void {
  target.addEventListener("error", (event: ErrorEvent) => logError(event.error, "Window", report, event));
  target.addEventListener("unhandledrejection", (event: PromiseRejectionEvent) => logError(event.reason, "Rejection", report));
}
