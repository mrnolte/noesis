// The names entities show, by IRI: one place for all rows, popups and messages, so that a label renamed anywhere, or
// another setting, renames the entity everywhere it shows. The core chooses the names; here they are only held.

import { commands, type AnnotationCell, type EntityName, type LiteralText, type NestedAnnotation, type Row, type TextBlock, type TokenDto } from "./api/bindings";
import { call } from "./api/core";
import { nameEntitiesBy } from "./i18n/i18n.svelte";

/** How many names are held: above it, those neither asked for nor read for the longest time go. */
export const HELD = 20_000;
/** How many entities one question names. */
const ASKED = 2_000;

interface Held extends EntityName {
  /** Whether it was told apart from the names of other entities. */
  settled: boolean;
  /** The question whose answer it is. */
  of: number;
}

/** The names of the entities of one project. */
export class EntityNames {
  /** The names held, the one read last at the end. Not reactive by itself: `version` tells of a change, and one that
   *  goes for lack of room tells nobody, so what shows it keeps it. */
  private readonly held = new Map<string, Held>();
  /** Changes when a name changes that somebody may show. */
  private version = $state(0);
  /** Read without a name being there: the names of these tell of themselves. */
  private readonly missed = new Set<string>();
  /** To be asked for, and what waits for that. */
  private queue: Set<string> | null = null;
  /** The questions on their way, by entity: the latest one each. */
  private readonly asking = new Map<string, { of: number; answered: Promise<void> }>();
  private questions = 0;
  private over = false;

  /** The name of `iri`, as the core knows it so far; `null` while it does not say, which it is then asked. */
  of(iri: string): EntityName | null {
    // Read first: whoever reads a name follows it, also one that is not there yet.
    void this.version;
    const name = this.held.get(iri);
    if (name !== undefined) {
      this.held.delete(iri);
      this.held.set(iri, name);
      return name;
    }
    if (this.over) return null;
    this.missed.add(iri);
    if (!this.asking.has(iri)) this.askSoon(iri);
    return null;
  }

  /** Has the names of `iris` there, for what shows them next: resolves when they are, or when the core gives none. */
  async load(iris: Iterable<string>): Promise<void> {
    const wanted: string[] = [];
    const waits = new Set<Promise<void>>();
    for (const iri of new Set(iris)) {
      if (this.held.has(iri)) continue;
      const asked = this.asking.get(iri);
      if (asked) waits.add(asked.answered);
      else wanted.push(iri);
    }
    for (const answered of this.ask(wanted)) waits.add(answered);
    await Promise.all(waits);
  }

  /** The components with `iris` changed, maybe their labels. */
  changed(iris: string[]): void {
    this.ask(iris.filter((iri) => this.held.has(iri) || this.asking.has(iri)));
  }

  /** Any name may be another one now: other settings, or the names are told apart. The old ones show until then. */
  renew(): void {
    // Also those on their way, whose answer may be of before.
    this.ask([...new Set([...this.held.keys(), ...this.asking.keys()])]);
  }

  /** The project is gone: no answer counts any more. */
  end(): void {
    this.over = true;
    this.queue = null;
    this.asking.clear();
  }

  private askSoon(iri: string) {
    if (this.queue === null) {
      this.queue = new Set();
      queueMicrotask(() => {
        const queue = this.queue;
        this.queue = null;
        if (queue) this.ask([...queue].filter((one) => !this.held.has(one) && !this.asking.has(one)));
      });
    }
    this.queue.add(iri);
  }

  /** Asks for `iris`, in several questions where they are many. */
  private ask(iris: string[]): Promise<void>[] {
    if (this.over) return [];
    const out: Promise<void>[] = [];
    for (let at = 0; at < iris.length; at += ASKED) out.push(this.question(iris.slice(at, at + ASKED)));
    return out;
  }

  private question(iris: string[]): Promise<void> {
    const of = ++this.questions;
    const answered = (async () => {
      // Without an answer what shows the entities stays as it is; the next change or reader asks again.
      const answer = await call(commands.entityNames(iris)).catch(() => null);
      if (this.over) return;
      let tell = false;
      iris.forEach((iri, at) => {
        if (this.asking.get(iri)?.of === of) this.asking.delete(iri);
        const name = answer?.names[at];
        if (name && this.take(iri, { ...name, settled: answer.settled, of })) tell = true;
      });
      this.makeRoom();
      if (tell) this.version++;
    })();
    for (const iri of iris) this.asking.set(iri, { of, answered });
    return answered;
  }

  /** Takes `name` for `iri`; returns whether what shows it changes. */
  private take(iri: string, name: Held): boolean {
    const before = this.held.get(iri);
    if (before !== undefined) {
      if (before.of > name.of) return false;
      // Before names are told apart the entity seems to have the name it shares: it keeps its own until the core knows
      // better, unless that name itself is another one.
      if (before.settled && !name.settled && before.own === name.own && name.text === (before.shared ?? before.text)) return false;
    }
    this.held.set(iri, name);
    if (before === undefined) return this.missed.delete(iri);
    return before.text !== name.text || before.own !== name.own;
  }

  private makeRoom() {
    let over = this.held.size - HELD;
    if (over <= 0) return;
    for (const iri of this.held.keys()) {
      if (over-- <= 0) break;
      this.held.delete(iri);
    }
  }
}

/** The names of the project the page shows. */
let current: EntityNames | null = $state.raw(null);

/** The page shows a project now whose entities `names` names; `null`: none. */
export function showNames(names: EntityNames | null): void {
  current = names;
}

/** `names` ends with its project; the page may show another one already. */
export function endNames(names: EntityNames): void {
  names.end();
  if (current === names) current = null;
}

/** The name of the entity `iri` in place of `written`, the short form it has in an axiom or text. */
export function nameOr(iri: string, written: string): string {
  const name = current?.of(iri);
  return name?.own ? name.text : written;
}

/** `token` as it shows: an entity by its name. */
export function shownToken(token: TokenDto): string {
  return token.type === "Entity" || token.type === "Iri" ? nameOr(token.iri, token.text) : token.text;
}

/** The axiom of `tokens` as it shows, on one line. */
export function shownText(tokens: TokenDto[]): string {
  return tokens.map(shownToken).join("");
}

/** The axiom of `tokens` as it is written, in a form that reads back: what is edited or copied. */
export function writtenText(tokens: TokenDto[]): string {
  return tokens.map((token) => token.text).join("");
}

function* irisInBlocks(blocks: TextBlock[]): Generator<string> {
  for (const block of blocks) {
    if (block.type === "Paragraph" || block.type === "Heading") {
      for (const run of block.runs) if (run.type === "Entity" && !run.own_text) yield run.iri;
    } else if (block.type === "List") {
      for (const item of block.items) yield* irisInBlocks(item);
    } else if (block.type === "Quote") yield* irisInBlocks(block.blocks);
  }
}

/** The entities `text` names. */
export function irisInText(text: LiteralText): Iterable<string> {
  return irisInBlocks(text.blocks);
}

/** The entities `tokens` name. */
export function* irisInTokens(tokens: TokenDto[]): Generator<string> {
  for (const token of tokens) if (token.type === "Entity" || token.type === "Iri") yield token.iri;
}

/** The entities an annotation names. */
export function* irisInCell(cell: AnnotationCell): Generator<string> {
  yield* irisInTokens([cell.property]);
  yield* irisInText(cell.value.display);
}

function* irisInNested(annotations: NestedAnnotation[]): Generator<string> {
  for (const one of annotations) {
    yield* irisInCell(one.cell);
    yield* irisInNested(one.annotations);
  }
}

/** The entities `rows` name where they show. */
export function* irisInRows(rows: Iterable<Row>): Generator<string> {
  for (const row of rows) {
    // An annotation shows as its cell, not as its tokens.
    if (row.annotation) yield* irisInCell(row.annotation);
    else yield* irisInTokens(row.tokens);
    yield* irisInNested(row.annotations);
    for (const owner of row.owners) if (owner.type === "Entity") yield owner.iri;
  }
}

nameEntitiesBy((iri) => current?.of(iri)?.text ?? null);
