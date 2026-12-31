// Which web ontologies are being fetched anew, wherever it was asked for.
import { commands, type TaskStatusDto } from "../api/bindings";
import { call } from "../api/core";

/** The addresses of web imports being fetched: every button for one of them turns and cannot be pressed. */
export class WebFetches {
  /** Asked for by this window: until the reload is done, which comes after the task. */
  #own: string[] = $state([]);
  constructor(private readonly tasks: () => readonly TaskStatusDto[]) {}

  /** Whether `address` is being fetched, by any window or by the core itself. */
  has(address: string): boolean {
    return this.#own.includes(address) || this.tasks().some((task) => task.fetches === address);
  }

  /** Fetches the import of `address` anew and loads it; `false` if that is going on already. */
  async refresh(address: string): Promise<boolean> {
    if (this.has(address)) return false;
    this.#own = [...this.#own, address];
    try {
      await call(commands.refreshImport(address));
      return true;
    } finally {
      this.#own = this.#own.filter((other) => other !== address);
    }
  }
}
