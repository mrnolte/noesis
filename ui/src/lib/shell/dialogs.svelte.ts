import type { AxiomIdDto, NewFileKind } from "../api/bindings";
import { untilGoingOn } from "../async/goingon.svelte";
import { Requests, type Ticket } from "../async/requests";
import type { FixDialog } from "../problems/dialogs";
import type { ScopeSetting } from "./scope";
import type { NewEntityContext } from "./workspace.svelte";

export interface Chooser {
  title: string;
  get: () => ScopeSetting;
  set: (next: ScopeSetting) => void;
  x: number;
  y: number;
  menu: { left: number; right: number } | null;
}

export type QuickfixRequest =
  | { type: "quickfixInput"; value: Extract<FixDialog, { type: "input" }> }
  | { type: "quickfixPreview"; value: Extract<FixDialog, { type: "preview" }> };

export type DialogRequest =
  | { type: "moveAxioms"; value: { ids: AxiomIdDto[]; to: number | null } }
  | { type: "newFile"; value: { kind: NewFileKind; folder: string } }
  | { type: "deleteFiles"; value: string[] }
  | { type: "deleteEntities"; value: { iris: string[]; names: string[] } }
  | { type: "newEntity"; value: NewEntityContext }
  | { type: "chooseOntologies"; value: Chooser }
  | { type: "renameProject" }
  | QuickfixRequest;

export class DialogRequests {
  private request = $state.raw<DialogRequest | null>(null);
  private ended = false;
  private readonly previews = new Requests();

  get current(): DialogRequest | null {
    return this.request;
  }

  find<T extends DialogRequest["type"]>(type: T): Extract<DialogRequest, { type: T }> | undefined {
    const request = this.request;
    return request?.type === type ? request as Extract<DialogRequest, { type: T }> : undefined;
  }

  /** Marks a preview that may become the next question after its contents arrive. */
  beginPreview() {
    return this.previews.next();
  }

  /** Runs `work` with the mark of a preview that is no longer wanted once the user goes on meanwhile. */
  preparePreview<T>(work: (ticket: Ticket) => Promise<T>): Promise<T> {
    return untilGoingOn(work, this.previews);
  }

  replace<T extends DialogRequest>(next: T): T {
    if (this.request === next) return next;
    if (this.ended) {
      this.cancel(next);
    } else {
      this.previews.drop();
      if (this.request) this.close(this.request);
      this.request = next;
    }
    return next;
  }

  close(request: DialogRequest) {
    if (this.request !== request) return;
    this.previews.drop();
    this.request = null;
    this.cancel(request);
  }

  end() {
    this.ended = true;
    this.previews.end();
    if (this.request) this.close(this.request);
  }

  private cancel(request: DialogRequest) {
    if (request.type === "quickfixInput") void request.value.resolve(null);
    if (request.type === "quickfixPreview") request.value.resolve(null);
  }
}

/** One outstanding submission per mounted dialog. Project effects belong to the captured session. */
export class DialogAction {
  busy = $state(false);

  async run(perform: () => Promise<void>, report: (error: unknown) => void) {
    if (this.busy) return;
    this.busy = true;
    try {
      await perform();
    } catch (error) {
      report(error);
    } finally {
      this.busy = false;
    }
  }
}
