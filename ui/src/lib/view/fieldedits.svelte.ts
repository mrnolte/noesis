// Edits of fields. What an edit is for is fixed when it begins: until its text goes out, the view may show something
// else, and another annotation may stand where the edited one stood. Own changes made meanwhile are followed: they
// give an annotation another mark and a prefix another name, which the answers of the core tell.

import { SvelteMap } from "svelte/reactivity";
import { commands, type AppliedDto, type FieldError, type FieldTarget, type FieldValueDto, type Renamed } from "../api/bindings";
import { call } from "../api/core";
import { msg } from "../i18n/i18n.svelte";
import { fieldError } from "./context";

/** How many changes of names are remembered: only a field open since before them asks. */
const REMEMBERED = 500;

/** What edits of the same thing share: they go out one after the other. */
function placeOf(target: FieldTarget): string {
  switch (target.type) {
    case "Row":
    case "AddAnnotation":
      return `axiom:${target.id.doc}:${target.id.key}`;
    case "AddToEntity":
      return `entity:${target.iri}`;
    case "AddToOntology":
      return `ontology:${target.doc}`;
    case "Header":
      return `header:${target.doc}`;
    case "Prefix":
      return `prefixes:${target.doc}`;
  }
}

/** The document `target` is in or adds to. */
function docOf(target: FieldTarget): number | null {
  return target.type === "Row" || target.type === "AddAnnotation" ? target.id.doc : target.doc;
}

/** The edits of fields of one project; it goes with the project. */
export class FieldEdits {
  /** Whether the project is still the one of the window. */
  constructor(readonly alive: () => boolean) {}

  /** The last edit under way of each place. */
  private readonly under = new SvelteMap<string, Promise<void>>();
  /** The revision of the last own change of each place. */
  private readonly changed = new SvelteMap<string, number>();
  private renamed: { place: string; revision: number; names: Map<string, string> }[] = $state.raw([]);

  /** Whether an edit of `place` waits for its answer. */
  busy(place: string): boolean {
    return this.under.has(place);
  }

  /** The revision of the last own change of `place`. */
  last(place: string): number {
    return this.changed.get(place) ?? 0;
  }

  /** What had the name `name` at revision `since` is named now. */
  named(place: string, name: string, since: number): string {
    for (const change of this.renamed) if (change.place === place && change.revision > since) name = change.names.get(name) ?? name;
    return name;
  }

  /** Runs `edit` of `place` after the ones before it, once what they changed is known. */
  async inTurn(place: string, edit: () => Promise<AppliedDto>): Promise<AppliedDto> {
    const run = (this.under.get(place) ?? Promise.resolve()).then(edit).then((answer) => {
      // An answer without effect may be of a revision with changes of others: they are none the user knows of.
      if (answer.effect) {
        this.changed.set(place, Math.max(answer.revision, this.last(place)));
        this.keep(place, answer.revision, answer.renamed);
      }
      return answer;
    });
    const over = run.then(
      () => {},
      () => {},
    );
    this.under.set(place, over);
    try {
      return await run;
    } finally {
      if (this.under.get(place) === over) this.under.delete(place);
    }
  }

  private keep(place: string, revision: number, list: Renamed[]) {
    if (list.length === 0) return;
    const names = new Map(list.map((one) => [one.before, one.after]));
    this.renamed = [...this.renamed, { place, revision, names }].slice(-REMEMBERED);
  }
}

/** The view an edit begins in. */
export interface EditedIn {
  /** Whether it shows what its tab points at; else nothing in it is edited. */
  live: boolean;
  /** The revision it shows. */
  revision(): number;
  /** Whether it still shows what it showed when the edit began. */
  here(): boolean;
  /** Once it shows a later revision than `revision`, or did not in time. */
  settled(revision: number): Promise<void>;
}

/** The edit of one field, from its beginning to its last answer. */
export class FieldEdit {
  /** The latest revision the user saw what is edited at. */
  private seen: number;
  private readonly since: number;
  private readonly place: string;

  constructor(
    private readonly edits: FieldEdits,
    private of: FieldTarget,
    private readonly view: EditedIn,
  ) {
    this.since = this.seen = view.revision();
    this.place = placeOf(of);
  }

  /** The document the text is for. */
  get doc(): number | null {
    return docOf(this.of);
  }

  /** What it is for, as it is named now. */
  get target(): FieldTarget {
    const { of } = this;
    if ((of.type === "Row" || of.type === "AddAnnotation") && of.annotation !== null) return { ...of, annotation: this.now(of.annotation) };
    if (of.type === "Prefix" && of.name !== null) return { ...of, name: this.now(of.name) };
    return of;
  }

  /** The mark of the annotation it is for, or to which it adds one. */
  get mark(): string | null {
    const { target } = this;
    return target.type === "Row" || target.type === "AddAnnotation" ? target.annotation : null;
  }

  private now(name: string): string {
    return this.edits.named(this.place, name, this.since);
  }

  /** Whether the view still shows what it showed when the edit began. */
  get here(): boolean {
    return this.view.here();
  }

  /** Whether an own change of what is edited is under way, or not in the view yet. */
  get changing(): boolean {
    return this.edits.busy(this.place) || this.edits.last(this.place) > this.view.revision();
  }

  /** Sends `value`; the error of the core if it refused it. */
  async send(value: FieldValueDto): Promise<FieldError | null> {
    if (!this.view.live) return { message: msg("view-loading-another"), range: null, part: "Field" };
    try {
      let before = 0;
      const answer = await this.edits.inTurn(this.place, async () => {
        const { view, place, edits } = this;
        if (this.here) this.seen = Math.max(this.seen, view.revision());
        before = Math.max(view.revision(), edits.last(place));
        return await call(commands.editField({ target: this.target, value, expected: Math.max(this.seen, edits.last(place)) }));
      });
      // The prefix is there now: what is typed on is for it.
      if (this.of.type === "Prefix" && this.of.name === null && value.type === "Prefix") this.of = { ...this.of, name: value.name };
      // The field stays as typed until the view shows the new row: no gap between the two.
      if (this.here && (answer.effect || answer.revision > before)) await this.view.settled(before);
      return null;
    } catch (err) {
      return this.edits.alive() ? fieldError(err) : null;
    }
  }
}
