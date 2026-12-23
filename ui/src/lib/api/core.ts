// Small helpers around the generated bindings (./bindings.ts, `just bindings`); no ontology logic here.

import type { ErrorDto } from "./bindings";

/** An error of the core, as the bindings deliver it. */
export class CoreError extends Error {
  readonly error: ErrorDto;

  constructor(error: ErrorDto) {
    super(error.message);
    this.error = error;
  }
}

type Result<T> = { status: "ok"; data: T } | { status: "error"; error: ErrorDto };

/** The data of a command's result; throws a `CoreError` for an error. */
export async function call<T>(result: Promise<Result<T>>): Promise<T> {
  const answer = await result;
  if (answer.status === "error") {
    throw new CoreError(answer.error);
  }
  return answer.data;
}

/** Whether the core refused because the change no longer means what its preview showed; nothing changed then. */
export function previewChanged(err: unknown): boolean {
  return err instanceof CoreError && err.error.code === "PreviewChanged";
}

/** Whether the core refused because the content changed since the revision the command named; nothing changed then. */
export function conflicting(err: unknown): boolean {
  return err instanceof CoreError && err.error.rejection?.type === "Conflict";
}

/**
 * Allows equal or newer revisions. Callers must separately guard request and project identity.
 */
export function newer<T extends { revision: number }>(current: T | null, next: T): boolean {
  return current === null || next.revision >= current.revision;
}
