// A project window ends when opening fails or is cancelled, or its project closes.
// The opening origin decides whether cancellation returns to the welcome window.

import { commands, type Message, type StartupInfo, type WelcomeAfter, type WindowOrigin } from "../api/bindings";
import { call, CoreError } from "../api/core";
import { t } from "../i18n/i18n.svelte";
import { fileName } from "../paths";
import { holdPage } from "./modal";
import { openDialogWords } from "./opendialog";
import type { OpenOutcome, Workspace } from "./workspace.svelte";

/** The answer to „This Window / New Window“. */
type Choice = "this" | "new" | "cancel";

/** The question „This Window / New Window“ for the project in `path`. */
interface Question {
  path: string;
  /** The project's folder or file name, for the dialog title. */
  name: string;
}

/** How long „Cancel“ waits before it asks the core again, in ms. */
const AGAIN = 100;

export class Opening {
  /** The question showing, if any. */
  question: Question | null = $state(null);
  private ws: Workspace;
  /** How the project of this window came to be: where cancelling returns to. */
  private origin: WindowOrigin | "ThisWindow" = "CommandLine";
  /** „Cancel“ was chosen for the opening under way: its project goes also if it opened just before. */
  private cancelled = false;

  constructor(ws: Workspace) {
    this.ws = ws;
  }

  /** The window starts: opens the project it was made for, if any. */
  async start(info: StartupInfo) {
    if (info.origin !== null) this.origin = info.origin;
    if (info.path === null) return;
    this.cancelled = false;
    await this.ws.open(info.path, false, (outcome) => void this.ended(outcome));
  }

  /** „Open…“: the native dialog, then as for a recent project. */
  async choose() {
    try {
      const path = await call(commands.chooseProject(openDialogWords(t("open-dialog-title"))));
      if (path !== null) await this.pick(path);
    } catch (err) {
      this.ws.report(err);
    }
  }

  /** Asks „This Window / New Window“ for a dialog choice or recent project. */
  async pick(path: string, name = fileName(path)) {
    // The native side knows what the same place is; the UI does not compare paths.
    if (this.ws.project !== null) {
      try {
        if (await call(commands.showsProject(path))) return;
      } catch (err) {
        this.ws.report(err);
        return;
      }
    }
    this.question = { path, name };
  }

  /** The name of the project this window still opens: until that ends, another one can only open in a new window. */
  get busy(): string | null {
    return this.ws.opening ? fileName(this.ws.openingPath ?? "") : null;
  }

  /** Answers the question showing; it stays for „This Window“ while the window opens a project. */
  async answer(choice: Choice) {
    if (choice === "this" && this.ws.opening) return;
    const question = this.question;
    this.question = null;
    if (question === null || choice === "cancel") return;
    if (choice === "new") {
      try {
        await call(commands.openInNewWindow(question.path));
      } catch (err) {
        this.ws.report(err);
      }
      return;
    }
    const origin = this.origin;
    this.origin = "ThisWindow";
    this.cancelled = false;
    const outcome = await this.ws.open(question.path, true, (o) => void this.ended(o));
    // The old project stayed: it came from where it came from.
    if (outcome.type === "kept" || outcome.type === "stayed" || outcome.type === "elsewhere") this.origin = origin;
  }

  /**
   * Cancels the opening under way; the window closes when the opening ends as cancelled. Before the core knows the
   * opening (its drive takes long to answer) there is nothing to close yet: asked again until there is.
   */
  async cancel() {
    this.cancelled = true;
    do {
      try {
        await call(commands.closeProject(true));
        return;
      } catch (err) {
        if (!(err instanceof CoreError && err.error.code === "NoProject")) {
          this.cancelled = false;
          this.ws.report(err);
          return;
        }
      }
      await new Promise((resolve) => setTimeout(resolve, AGAIN));
    } while (this.ws.opening);
  }

  /** Closes the project once its windows agreed, then shows welcome even if other projects remain. */
  async closeProject() {
    await this.ws.close(() => this.closeWindow("Always", null));
  }

  private async ended(outcome: OpenOutcome) {
    switch (outcome.type) {
      case "opened":
        if (this.cancelled) await this.ended({ type: "cancelled" });
        return;
      case "kept":
      case "stayed":
        return;
      case "elsewhere":
        // Opened for that project only, and another window has it.
        if (this.ws.project === null) await this.closeWindow("Never", null);
        return;
      case "cancelled":
        await this.closeWindow(this.origin === "NewWindow" ? "Never" : "Always", null);
        return;
      case "failed":
        await this.closeWindow("Always", outcome.message);
        return;
    }
  }

  /** The window has no project left and takes no input until it closes; it takes some again if it has to stay. */
  private async closeWindow(welcome: WelcomeAfter, error: Message | null) {
    try {
      await holdPage(() => call(commands.closeProjectWindow(welcome, error)));
    } catch (err) {
      this.ws.report(err);
    }
  }
}
