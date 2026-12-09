// A project window ends when opening fails or is cancelled, or its project closes.
// The opening origin decides whether cancellation returns to the welcome window.

import { commands, type StartupInfo, type WelcomeAfter, type WindowOrigin } from "../api/bindings";
import { call } from "../api/core";
import { projectName } from "./recent";
import type { OpenOutcome, Workspace } from "./workspace.svelte";

/** The answer to „This Window / New Window“. */
type Choice = "this" | "new" | "cancel";

/** The question „This Window / New Window“ for the project in `path`. */
interface Question {
  path: string;
  /** The project's folder or file name, for the dialog title. */
  name: string;
}

export class Opening {
  /** The question showing, if any. */
  question: Question | null = $state(null);
  private ws: Workspace;
  /** How the project of this window came to be: where cancelling returns to. */
  private origin: WindowOrigin | "ThisWindow" = "CommandLine";

  constructor(ws: Workspace) {
    this.ws = ws;
  }

  /** The window starts: opens the project it was made for, if any. */
  async start(info: StartupInfo) {
    if (info.origin !== null) this.origin = info.origin;
    if (info.path === null) return;
    await this.ws.open(info.path, false, (outcome) => void this.ended(outcome));
  }

  /** „Open…“: the native dialog, then as for a recent project. */
  async choose() {
    try {
      const path = await call(commands.chooseProject());
      if (path !== null) await this.pick(path);
    } catch (err) {
      this.ws.report(err);
    }
  }

  /** Asks „This Window / New Window“ for a dialog choice or recent project. */
  async pick(path: string, name = projectName(path)) {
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

  /** Answers the question showing. */
  async answer(choice: Choice) {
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
    const outcome = await this.ws.open(question.path, true, (o) => void this.ended(o));
    // The old project stayed: it came from where it came from.
    if (outcome.type === "kept" || outcome.type === "stayed" || outcome.type === "elsewhere") this.origin = origin;
  }

  /** Cancels the opening under way; the window closes when the opening ends as cancelled. */
  async cancel() {
    try {
      await call(commands.closeProject(true));
    } catch (err) {
      this.ws.report(err);
    }
  }

  /** Closes the project once its windows agreed, then shows welcome even if other projects remain. */
  async closeProject() {
    await this.ws.close(() => this.closeWindow("Always", null));
  }

  private async ended(outcome: OpenOutcome) {
    switch (outcome.type) {
      case "opened":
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

  private async closeWindow(welcome: WelcomeAfter, error: string | null) {
    try {
      await call(commands.closeProjectWindow(welcome, error));
    } catch (err) {
      this.ws.report(err);
    }
  }
}
