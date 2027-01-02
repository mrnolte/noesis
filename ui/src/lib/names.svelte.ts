// The names entities show, by IRI: one place for all rows, popups and messages, so that a label renamed anywhere, or
// another setting, renames the entity everywhere it shows. The core chooses the names; here they are only held.

import {
  commands,
  type AnnotationCell,
  type Arg,
  type Diagnostic,
  type EntityName,
  type LiteralText,
  type Message,
  type NestedAnnotation,
  type QuickFixPreview,
  type ReferenceView,
  type Row,
  type TextBlock,
  type TextRun,
  type TokenDto,
} from "./api/bindings";
import { call } from "./api/core";
import { nameEntitiesBy, worded, wordedBy } from "./i18n/i18n.svelte";

/** How many names are held: above it, those neither asked for nor read for the longest time go. */
export const HELD = 20_000;
/** How many entities one question names. */
const ASKED = 2_000;
/** How much of a name shows in a menu or on a button, in characters: a label can be a whole paragraph. */
const LONGEST_IN_MENU = 60;
/** How long names hold back what shows them, in milliseconds. */
const NAMES_WAIT = 1000;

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

  /** The name of `iri` if it is there, for what does not follow it. */
  peek(iri: string): string | null {
    const name = this.held.get(iri);
    return name?.own ? name.text : null;
  }

  /** Whether the names of all `iris` are there. */
  has(iris: Iterable<string>): boolean {
    for (const iri of iris) if (!this.held.has(iri)) return false;
    return true;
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

  /** As {@link load}, but only shortly: a core that does not answer keeps nothing from showing. */
  async loadShortly(iris: Iterable<string>): Promise<void> {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const late = new Promise<void>((resolve) => (timer = setTimeout(resolve, NAMES_WAIT)));
    await Promise.race([this.load(iris), late]);
    clearTimeout(timer);
  }

  /** The model changed, the components with `iris`, maybe their labels. An entity nobody shows can take the name of one
   *  that shows, or give it back: the core is asked in any case, if for no name. It then looks whether what tells names
   *  apart still fits, which costs next to nothing, and only if not makes it anew in the background. */
  changed(iris: string[]): void {
    if (this.over || (this.held.size === 0 && this.asking.size === 0)) return;
    const shown = iris.filter((iri) => this.held.has(iri) || this.asking.has(iri));
    if (shown.length > 0) this.ask(shown);
    else void call(commands.entityNames([])).catch(() => {});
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

  /** Takes `name` for `iri`; returns whether what shows it changes, or what a search found it by. */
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
    return before.text !== name.text || before.short !== name.short || before.own !== name.own;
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

/** The name of the entity `iri` where it is written in no form of its own, as in a message: without a name, its short
 *  form, and without a prefix for that the end of its IRI. */
export function nameOf(iri: string): string {
  const name = current?.of(iri);
  // A short form in brackets is the whole IRI; a label may begin like one.
  if (name && (name.own || !name.text.startsWith("<"))) return name.text;
  return iri.replace(/[#/]+$/, "").split(/[#/]/).pop() || iri;
}

/** The short form of `iri` without brackets, as the search finds it; `null` while the core does not say. */
export function shortOf(iri: string): string | null {
  return current?.of(iri)?.short.replace(/^<(.*)>$/, "$1") ?? null;
}

const onOneLine = (name: string) => name.replace(/\s+/g, " ").trim();

/** Whether `name` of the entity `iri` is made of it: the IRI itself, also in brackets, or its end, also after a prefix. */
function madeOf(iri: string, name: string): boolean {
  const bare = name.replace(/^<(.*)>$/, "$1");
  return iri.endsWith(bare) || iri.endsWith(bare.slice(bare.indexOf(":") + 1));
}

/** The name `name` of the entity `iri` as a menu has room for it: of a long one the beginning, up to the end of a word.
 *  IRIs differ at their end most often: one keeps it, and loses its middle. */
function cutName(iri: string, name: string): string {
  const line = [...onOneLine(name)];
  if (line.length <= LONGEST_IN_MENU) return line.join("");
  if (madeOf(iri, name)) return `${line.slice(0, 24).join("")}…${line.slice(25 - LONGEST_IN_MENU).join("")}`;
  const start = line.slice(0, LONGEST_IN_MENU).join("");
  const space = line[LONGEST_IN_MENU] === " " ? -1 : start.lastIndexOf(" ");
  return `${(space > 0 ? start.slice(0, space) : start).trimEnd()}…`;
}

/** The name of `iri` as a message says it, in place of `iri` in brackets: `null` while there is none. */
function saidName(iri: string, cut: boolean): string | null {
  const name = current?.of(iri);
  if (!name) return null;
  return cut ? cutName(iri, name.text) : onOneLine(name.text);
}

/** The entity `iri` on a button, as {@link labelsOf} names it in a menu. */
export function labelNameOf(iri: string, cut: boolean): string {
  return saidName(iri, cut) ?? `<${iri}>`;
}

/** What an entry of a menu or a button says, and its tip, if that says more. */
export interface Label {
  label: string;
  title: string | undefined;
}

/** `texts` for the entries of one menu, or buttons beside each other: `cut`, unless two would read alike. */
export function labelsApart(texts: { cut: string; whole: string }[]): Label[] {
  const wholes = new Map<string, Set<string>>();
  for (const { cut, whole } of texts) wholes.set(cut, (wholes.get(cut) ?? new Set()).add(whole));
  return texts.map(({ cut, whole }) => (cut === whole || wholes.get(cut)!.size > 1 ? { label: whole, title: undefined } : { label: cut, title: whole }));
}

/** `messages` as the entries of one menu, or buttons beside each other, say them: with long names cut. Everywhere else
 *  names are whole. */
export function labelsOf(messages: Message[]): Label[] {
  return labelsApart(messages.map((message) => ({ cut: wordedBy(message, (iri) => saidName(iri, true)), whole: worded(message) })));
}

/** The entity `iri` in a menu, as {@link nameOr} names it. */
export function cutNameOr(iri: string, written: string): string {
  return cutName(iri, nameOr(iri, written));
}

/** The name of `iri` if it is known already, without asking for it. */
export function heldName(iri: string): string | null {
  return current?.peek(iri) ?? null;
}

/** The value of `answer` once the names of the entities `iris` finds in it are there: it shows them from the start. It
 *  waits for them only shortly. */
export async function withNames<T>(answer: Promise<T>, iris: (value: NonNullable<T>) => Iterable<string>): Promise<T> {
  const value = await answer;
  // Nothing: a window without a core behind it.
  if (value !== null && value !== undefined) await current?.loadShortly(iris(value));
  return value;
}

/** `token` as it shows: an entity by its name. */
export function shownToken(token: TokenDto): string {
  return token.type === "Entity" || token.type === "Iri" ? nameOr(token.iri, token.text) : token.text;
}

/** The axiom of `tokens` as it shows, on one line. */
export function shownText(tokens: TokenDto[]): string {
  return tokens.map(shownToken).join("");
}

/** The axiom of `tokens` in a message, which names its entities where it shows. */
export function lineOf(tokens: TokenDto[]): Arg {
  const value = tokens.map((token): Arg => (token.type === "Entity" || token.type === "Iri" ? { type: "Entity", value: token.iri } : { type: "Text", value: token.text }));
  return { type: "Line", value };
}

/** The axiom of `tokens` as it is written, in a form that reads back: what is edited or copied. */
export function writtenText(tokens: TokenDto[]): string {
  return tokens.map((token) => token.text).join("");
}

function* irisInRuns(runs: TextRun[]): Generator<string> {
  for (const run of runs) if (run.type === "Entity" && !run.own_text) yield run.iri;
}

function* irisInBlocks(blocks: TextBlock[]): Generator<string> {
  for (const block of blocks) {
    if (block.type === "Paragraph" || block.type === "Heading") yield* irisInRuns(block.runs);
    else if (block.type === "Table") {
      for (const row of [block.head, ...block.rows]) for (const cell of row) yield* irisInRuns(cell);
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

/** The entities `message` names. */
export function* irisInMessage(message: Message): Generator<string> {
  for (const arg of Object.values(message.args)) yield* irisInArg(arg);
}

function* irisInArg(arg: Arg): Generator<string> {
  if (arg.type === "Entity") yield arg.value;
  else if (arg.type === "Message") yield* irisInMessage(arg.value);
  else if (arg.type === "List" || arg.type === "Line") for (const item of arg.value) yield* irisInArg(item);
}

/** The entities `problems` name: in what is wrong, where, and what would fix it. */
export function* irisInProblems(problems: Iterable<Diagnostic>): Generator<string> {
  for (const d of problems) {
    yield* irisInMessage(d.message);
    for (const fix of d.fixes) yield* irisInMessage(fix.title);
    for (const { anchor, view } of [...d.locations, ...d.related]) {
      if (anchor?.type === "Entity") yield anchor.iri;
      else if (view?.type === "Entity") yield view.iri;
    }
  }
}

/** The entities the preview of a change names. */
export function* irisInPreview(preview: QuickFixPreview): Generator<string> {
  for (const row of [...preview.removed, ...preview.added]) yield* irisInTokens(row.tokens);
  for (const message of [...preview.other, ...preview.warnings]) yield* irisInMessage(message);
}

/** The entities the popup of the entity `view` names besides itself. */
export function* irisInReference(view: Pick<ReferenceView, "annotations"> & Partial<Pick<ReferenceView, "axioms">>): Generator<string> {
  for (const annotation of view.annotations) yield* irisInCell(annotation.cell);
  for (const axiom of view.axioms ?? []) yield* irisInTokens(axiom.tokens);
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

nameEntitiesBy((iri) => saidName(iri, false));
