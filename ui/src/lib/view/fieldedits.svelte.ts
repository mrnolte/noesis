// Edits of fields. What an edit is for is fixed when it begins: until its text goes out, the view may show something
// else, and another annotation may stand where the edited one stood. Own changes made meanwhile are followed: they
// give an annotation another mark and a prefix another name, which the answers of the core tell. By them a row of a view
// stays the one of its annotation, with its popup, its menu and the focus.

import { SvelteMap, SvelteSet } from "svelte/reactivity";
import { commands, type AppliedDto, type FieldError, type FieldTarget, type FieldValueDto, type Renamed } from "../api/bindings";
import { call } from "../api/core";
import { msg } from "../i18n/i18n.svelte";
import { fieldError } from "./context";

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

/** What edits of the annotations of the axiom `axiom` (`doc:key`) share. */
const axiomPlace = (axiom: string): string => `axiom:${axiom}`;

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
  /** What own changes of each place named anew, the earliest first. All of a session: a row is known by them. */
  private readonly renamed = new SvelteMap<string, { revision: number; names: Map<string, string> }[]>();
  /** The steps through the history under way: which axioms they change is known with their answers. */
  private readonly steps = new SvelteSet<Promise<void>>();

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
    for (const change of this.renamed.get(place) ?? []) if (change.revision > since) name = change.names.get(name) ?? name;
    return name;
  }

  /** Which annotation of the axiom `axiom` (`doc:key`) has the mark `mark` at `revision`: the same through own changes,
   *  which give it another mark, and never that of another annotation of the axiom. It is the mark the annotation had
   *  first; one that took a mark another had before is told from that one by `@` and the revision. */
  identity(axiom: string, mark: string, revision: number): string {
    const changes = this.renamed.get(axiomPlace(axiom)) ?? [];
    let name = mark;
    for (let i = changes.length - 1; i >= 0; i--) {
      const { revision: at, names } = changes[i];
      if (at > revision) continue;
      const before = [...names].find(([, after]) => after === name)?.[0];
      if (before !== undefined) name = before;
      else if (names.has(name)) return `${name}@${at}`;
    }
    return name;
  }

  /** The mark the annotation `identity` of the axiom `axiom` has now. */
  markOf(axiom: string, identity: string): string {
    const [name, since] = identity.split("@");
    return this.named(axiomPlace(axiom), name, Number(since ?? -1));
  }

  /** Whether own changes gave annotations of the axiom `axiom` other marks. */
  hasNamed(axiom: string): boolean {
    return this.renamed.has(axiomPlace(axiom));
  }

  /** Whether an own change of the axiom `axiom` may be under way: a view can bring it before its answer. */
  awaits(axiom: string): boolean {
    return this.steps.size > 0 || this.under.has(axiomPlace(axiom));
  }

  /** Once the changes under way of the axioms `axioms` are answered. */
  async answered(axioms: string[]): Promise<void> {
    await Promise.all([...this.steps, ...axioms.map((axiom) => this.under.get(axiomPlace(axiom)))]);
  }

  /** A step back or forth in the history: what it changes is known with its answer, as for an edit. */
  async step(run: Promise<AppliedDto>): Promise<void> {
    const taken = run.then((answer) => {
      // Grouped in one pass: a step over a large merge names thousands of axioms.
      const byAxiom = new Map<string, Renamed[]>();
      for (const one of answer.renamed) {
        const { axiom } = one;
        if (!axiom) continue;
        const place = axiomPlace(`${axiom.doc}:${axiom.key}`);
        const names = byAxiom.get(place);
        if (names) names.push(one);
        else byAxiom.set(place, [one]);
      }
      for (const [place, renamed] of byAxiom) this.took(place, { ...answer, renamed });
    });
    const over = taken.catch(() => {});
    this.steps.add(over);
    try {
      await taken;
    } finally {
      this.steps.delete(over);
    }
  }

  /** Runs `edit` of `place` after the ones before it, once what they changed is known. */
  async inTurn(place: string, edit: () => Promise<AppliedDto>): Promise<AppliedDto> {
    const run = (this.under.get(place) ?? Promise.resolve()).then(edit).then((answer) => {
      // An answer without effect may be of a revision with changes of others: they are none the user knows of.
      if (answer.effect) this.took(place, answer);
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

  private took(place: string, { revision, renamed }: { revision: number; renamed: Renamed[] }) {
    this.changed.set(place, Math.max(revision, this.last(place)));
    if (renamed.length === 0) return;
    const names = new Map(renamed.map((one) => [one.before, one.after]));
    const all = [...(this.renamed.get(place) ?? []), { revision, names }];
    this.renamed.set(place, all.sort((a, b) => a.revision - b.revision));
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
  /** Whether it is for an axiom its own first answer made, which the field never showed as the view has it. */
  private made = false;
  private readonly since: number;
  private place: string;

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
        if (this.here && !this.made) this.seen = Math.max(this.seen, view.revision());
        before = Math.max(view.revision(), edits.last(place));
        return await call(commands.editField({ target: this.target, value, expected: Math.max(this.seen, edits.last(place)) }));
      });
      // The prefix is there now: what is typed on is for it.
      if (this.of.type === "Prefix" && this.of.name === null && value.type === "Prefix") this.of = { ...this.of, name: value.name };
      // So is the axiom: what is typed on changes it, instead of making a second one.
      const { of } = this;
      if ((of.type === "AddToEntity" || of.type === "AddToOntology") && answer.created.length === 1) {
        this.of = { type: "Row", id: answer.created[0], annotation: null, subject: of.type === "AddToEntity" ? of.iri : null };
        this.place = placeOf(this.of);
        this.seen = answer.revision;
        this.made = true;
      }
      // The field stays as typed until the view shows the new row: no gap between the two.
      if (this.here && (answer.effect || answer.revision > before)) await this.view.settled(before);
      return null;
    } catch (err) {
      return this.edits.alive() ? fieldError(err) : null;
    }
  }
}
