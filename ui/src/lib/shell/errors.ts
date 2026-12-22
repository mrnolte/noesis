// Each window entry installs error reporting to the native app log.

import { commands, type UiError } from "../api/bindings";

/** Sends one error to the log; by default the bridge command `log_ui_error`. */
export type Report = (error: UiError) => Promise<void>;

/**
 * The text of anything thrown or rejected: `Error` with message and stack, else its JSON or string form. Never throws,
 * also not for an object that has neither (cyclic, without prototype).
 */
export function describe(reason: unknown): { message: string; stack: string | null } {
  if (reason instanceof Error) {
    return { message: reason.message || reason.name, stack: reason.stack ?? null };
  }
  if (typeof reason === "string") return { message: reason, stack: null };
  for (const text of [() => JSON.stringify(reason), () => String(reason)]) {
    try {
      const message = text();
      if (message !== undefined) return { message, stack: null };
    } catch {
      // The next form.
    }
  }
  return { message: Object.prototype.toString.call(reason), stack: null };
}

/** Sends `error` through `report`; a report that throws or rejects is dropped, so that it raises no further error. */
function send(report: Report, error: UiError): void {
  try {
    report(error).catch(() => {});
  } catch {
    // Dropped as well.
  }
}

/** Sends `reason` to the log as from `source`; a failing report is dropped, so that it raises no further error. */
export function logError(reason: unknown, source: string, report: Report = commands.logUiError): void {
  const { message, stack } = describe(reason);
  send(report, { message, source, stack });
}

/**
 * Reports `error` events (`window.onerror`) and `unhandledrejection` of `target` through `report`. A failing report
 * is dropped: it must not raise a further error that would be reported again.
 */
export function reportErrors(target: Window = window, report: Report = commands.logUiError): void {
  target.addEventListener("error", (event: ErrorEvent) => {
    const { message, stack } = describe(event.error ?? event.message);
    const source = event.filename ? `${event.filename}:${event.lineno}:${event.colno}` : null;
    send(report, { message: event.message || message, source, stack });
  });
  target.addEventListener("unhandledrejection", (event: PromiseRejectionEvent) => logError(event.reason, "unhandledrejection", report));
}
