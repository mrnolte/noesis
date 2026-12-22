// The question whether to add declarations a change needs: the core refused the change and keeps it under a token
// until the user decides.

import { commands, type ErrorDto } from "../api/bindings";
import { call, CoreError } from "../api/core";

/** A change waiting for declarations: the IRIs to declare and the token the core keeps the change under. */
type DeclarationsQuestion = { iris: string[]; token: number };

export class MissingDeclarations {
  question: DeclarationsQuestion | null = $state(null);
  private report: (err: unknown) => void;

  constructor(report: (err: unknown) => void) {
    this.report = report;
  }

  /** Asks about `error` if it is a change waiting for declarations; `true` if it asks. */
  ask(error: ErrorDto): boolean {
    const token = error.declarations?.token;
    if (error.code !== "MissingDeclarations" || token === null || token === undefined) return false;
    this.question = { iris: error.declarations?.iris ?? [], token };
    return true;
  }

  /** „Add Declarations“: the change applies with them; `remember` adds them without asking from now on. If the
   *  decision cannot be kept (the settings cannot be written), the core keeps the change waiting, and so does the
   *  question, unless another one came meanwhile: it can be added without remembering, or cancelled. */
  async add(remember: boolean) {
    const question = this.question;
    this.question = null;
    if (question === null) return;
    try {
      await call(commands.addDeclarations(question.token, remember));
    } catch (err) {
      if (remember && this.question === null && err instanceof CoreError && err.error.code === "Io") this.question = question;
      this.report(err);
    }
  }

  /** „Cancel“: the change is dropped, here and in the core. */
  cancel() {
    const question = this.question;
    this.question = null;
    if (question !== null) void Promise.resolve(commands.discardDeclarations(question.token)).catch(() => {});
  }

  /** The project closed: the core dropped the change with it. */
  reset() {
    this.question = null;
  }
}
