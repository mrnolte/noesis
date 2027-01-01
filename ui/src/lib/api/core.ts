// Small helpers around the generated bindings (./bindings.ts, `just bindings`); no ontology logic here.

import type { ErrorDto, Message } from "./bindings";
import { foreign, withIris } from "../i18n/i18n.svelte";

/** An error with a message for the user. */
export class Refused extends Error {
  constructor(readonly why: Message) {
    // In English and without names of entities, as an error may reach a log; what shows is the message (`messageOf`).
    super(withIris(why, "en"));
  }
}

/** An error of the core, as the bindings deliver it. */
export class CoreError extends Refused {
  constructor(readonly error: ErrorDto) {
    super(error.message);
  }
}

/** Anything caught, but no `Message`: a refusal known by its message is a `Refused`. */
export type Caught<T> = Extract<T, Message> extends never ? T : never;

/** What `err` says, for places that keep it and word it when they show it. */
export function messageOf<T>(err: Caught<T>): Message {
  if (err instanceof Refused) return err.why;
  return foreign(err instanceof Error ? err.message : String(err));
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
