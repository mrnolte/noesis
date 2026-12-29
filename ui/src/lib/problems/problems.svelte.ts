// Per-tab problems indexed by core-provided anchors. The core also decides which problems count.

import { commands, type AxiomIdDto, type Severity, type ViewProblem, type ViewRef } from "../api/bindings";
import { call, newer } from "../api/core";
import { Requests } from "../async/requests";
import { join, type Mark } from "./anchors";

/** How long a burst of diagnostic changes waits before the problems are fetched again. */
const SETTLE_MS = 120;

function axiomKey(id: AxiomIdDto): string {
  return `${id.doc}:${id.key}`;
}

/** The problems of the elements of one view, by element. */
export class TabProblems {
  /** The answer of the core; replaced as a whole. */
  private data = $state.raw<{ revision: number; partial: boolean; problems: ViewProblem[] } | null>(null);
  /** Problems of a rejected command: shown until the next change of the model or Esc. */
  private transient = $state.raw<ViewProblem[]>([]);
  private timer: ReturnType<typeof setTimeout> | null = null;
  private loads = new Requests();
  private ref: (() => ViewRef | null) | null = null;

  /** All problems, the transient ones last. */
  readonly all = $derived([...(this.data?.problems ?? []), ...this.transient]);
  /** The problems that count (pills, F2), in the order of the view. */
  readonly counted = $derived(this.all.filter((p) => p.counted));
  /** Whether the first answer is not there yet. */
  readonly pending = $derived(this.data === null);
  loading = $state(false);
  /** The check is not finished: what shows is what it found so far, the open tabs first. */
  readonly checking = $derived(this.data?.partial === true);
  readonly revision = $derived(this.data?.revision ?? 0);

  private readonly byAxiom = $derived.by(() => {
    const out = new Map<string, ViewProblem[]>();
    for (const p of this.all) {
      if (p.anchor.type !== "Row") continue;
      const key = axiomKey(p.anchor.axiom);
      const list = out.get(key);
      if (list) list.push(p);
      else out.set(key, [p]);
    }
    return out;
  });

  /** The problems at row `id` (Row anchors). */
  ofAxiom(id: AxiomIdDto): ViewProblem[] {
    return this.byAxiom.get(axiomKey(id)) ?? [];
  }

  /** The mark of the problems whose anchor `pick` accepts. */
  private mark(pick: (p: ViewProblem) => boolean): Mark | null {
    let mark: Mark | null = null;
    for (const p of this.all) if (pick(p)) mark = join(mark, p);
    return mark;
  }

  /** The mark of prefix `name` of document `doc`. */
  prefix(doc: number, name: string): Mark | null {
    return this.mark((p) => p.anchor.type === "Prefix" && p.anchor.doc === doc && p.anchor.name === name);
  }

  /** The mark of a header field of `doc`. */
  header(doc: number, field: "OntologyIri" | "VersionIri"): Mark | null {
    return this.mark((p) => p.anchor.type === "Header" && p.anchor.doc === doc && p.anchor.field === field);
  }

  /** The mark of the IRI line of entity `iri`. */
  entity(iri: string): Mark | null {
    return this.mark((p) => p.anchor.type === "Entity" && p.anchor.iri === iri);
  }

  /** The mark of the declaration pill of `doc` for entity `iri`. */
  declaration(doc: number, iri: string): Mark | null {
    return this.mark((p) => p.anchor.type === "Entity" && p.anchor.iri === iri && p.anchor.doc === doc);
  }

  /** The most severe problem of the counted ones, for the pills' color. */
  worst(): Severity | null {
    const order: Severity[] = ["Error", "Warning", "WeakWarning"];
    return order.find((s) => this.counted.some((p) => p.severity === s)) ?? null;
  }

  /**
   * Fetches the problems of `ref` now; an answer older than the one shown is dropped. `ref` is asked again
   * on every later fetch, so a tab that shows another target asks for that one.
   */
  async load(ref: () => ViewRef | null) {
    this.ref = ref;
    const target = ref();
    if (target === null) return;
    const ticket = this.loads.next();
    this.loading = true;
    try {
      const answer = await call(commands.viewProblems(target));
      if (!ticket.current) return;
      if (this.data === null || newer(this.data, answer)) this.data = answer;
    } catch {
      // The view is gone or the project closed: the marks stay as they are.
    } finally {
      if (ticket.current) this.loading = false;
    }
  }

  /** The diagnostics changed (or the model did): fetches again once the burst is over. */
  changed() {
    if (this.timer !== null) clearTimeout(this.timer);
    this.timer = setTimeout(() => {
      this.timer = null;
      if (this.ref) void this.load(this.ref);
    }, SETTLE_MS);
  }

  /** Forgets the problems: another target (the preview tab) shows. */
  reset() {
    this.loading = false;
    this.data = null;
    this.transient = [];
    this.loads.drop();
  }

  /** Marks problems of a rejected command until the model changes or Esc. */
  setTransient(problems: ViewProblem[]) {
    this.transient = problems;
  }

  clearTransient() {
    if (this.transient.length > 0) this.transient = [];
  }

  dispose() {
    if (this.timer !== null) clearTimeout(this.timer);
    this.timer = null;
    this.ref = null;
    this.loads.drop();
  }
}
