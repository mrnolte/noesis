// The words of the app in the language of the user: messages of the core and of the windows, worded when they are
// shown. Everything here reads the language reactively, so a change of the setting words the page anew.

import { FluentBundle, FluentResource, type FluentVariable } from "@fluent/bundle";
import deCore from "../../../../locales/de/core.ftl?raw";
import deUi from "../../../../locales/de/ui.ftl?raw";
import enCore from "../../../../locales/en/core.ftl?raw";
import enUi from "../../../../locales/en/ui.ftl?raw";
import type { Arg, Language as Speech, LanguageChoice, Message } from "../api/bindings";
import { uiSettings } from "../settings.svelte";
import type { Messages } from "./messages";

/** A language the app speaks, as language tag. */
export type Language = "en" | "de";

/** A piece of a worded message: text, or a reference the page shows as one. */
export type Segment = Exclude<Extract<Arg, { value: string }>, { type: "Case" }>;

/** An argument given in the code of the UI: a text is shown as it is, a number chooses singular or plural, a message
 *  is worded with the one it stands in. */
export type Given = Arg | Message | string | number;

type Args<K extends keyof Messages> = [Messages[K]] extends [never] ? [] : [args: { [name in Messages[K]]: Given }];

function bundleOf(language: Language, texts: string[]): FluentBundle {
  // Without the marks around arguments of another direction, which would end up in what is copied.
  const bundle = new FluentBundle(language, { useIsolating: false });
  for (const text of texts) bundle.addResource(new FluentResource(text));
  return bundle;
}

const bundles: Record<Language, FluentBundle> = {
  en: bundleOf("en", [enCore, enUi]),
  de: bundleOf("de", [deCore, deUi]),
};

/** A catalog key alone names a notice without exposing its arguments. */
export function noticeId(message: Message): string {
  return bundles.en.hasMessage(message.id) ? message.id : "unknown";
}

/** The language `choice` means on a system that prefers `system` (language tags, the first most): its first language
 *  the app speaks, else English. The core names entities by the same rule (`LanguageChoice::shown`). */
export function languageOf(choice: LanguageChoice, system: readonly string[]): Language {
  if (choice === "English") return "en";
  if (choice === "German") return "de";
  for (const tag of system) {
    const language = tag.toLowerCase().split("-")[0];
    if (language === "en" || language === "de") return language;
  }
  return "en";
}

/** The language of this page. */
export function language(): Language {
  return languageOf(uiSettings.current?.language ?? "System", navigator.languages);
}

/** The locale for dates and times: the system's own region where it speaks the language of the page. */
export function region(): string {
  const here = language();
  return navigator.languages.find((tag) => tag.toLowerCase().split("-")[0] === here) ?? { en: "en-GB", de: "de-DE" }[here];
}

/** What the core searches for in the words of this page. Without a text the language does not matter and stays the
 *  same: then a change of the language is no new question. */
export function searchOf(text: string): { text: string | null; language: Speech } {
  if (text === "") return { text: null, language: "English" };
  return { text, language: language() === "de" ? "German" : "English" };
}

/** Whether `a` and `b` say the same, whatever the language. */
export function sameMessage(a: Message, b: Message): boolean {
  const key = ({ id, args }: Message) =>
    JSON.stringify([id, Object.entries(args).sort(([x], [y]) => (x < y ? -1 : 1))], (_, value) =>
      value !== null && typeof value === "object" && "id" in value && "args" in value ? key(value as Message) : value,
    );
  return key(a) === key(b);
}

/** An argument that chooses among the cases of the words, e.g. the kind of an entity. */
export const oneOf = (value: string): Arg => ({ type: "Case", value });

/** A message for the core or for later: its id with its arguments, not worded yet. */
export function msg<K extends keyof Messages>(id: K, ...[args]: Args<K>): Message {
  const given = Object.entries<Given>(args ?? {});
  return {
    id,
    args: Object.fromEntries(
      given.map(([name, arg]): [string, Arg] => {
        if (typeof arg === "string") return [name, { type: "Text", value: arg }];
        if (typeof arg === "number") return [name, { type: "Number", value: arg }];
        if ("id" in arg) return [name, { type: "Message", value: arg }];
        return [name, arg];
      }),
    ),
  };
}

/** The words of someone else (the system, a parser) as a message: the same in every language. */
export const foreign = (text: string): Message => msg("foreign", { text });

/** Around the number of an argument in what Fluent formats: arguments are put in afterwards, so that nothing in them
 *  is taken for a part of the message, and references stay references. */
const PLACE = /\uE000(\d+)\uE001/;

function push(out: Segment[], text: string) {
  const last = out.at(-1);
  if (text === "") return;
  if (last?.type === "Text") out[out.length - 1] = { type: "Text", value: last.value + text };
  else out.push({ type: "Text", value: text });
}

function writeArg(arg: Arg, tag: Language, out: Segment[]) {
  if (arg.type === "Text" || arg.type === "Case") push(out, arg.value);
  else if (arg.type === "Number") push(out, arg.value.toLocaleString(tag));
  else if (arg.type === "Message") write(arg.value, tag, out);
  else if (arg.type === "List") {
    arg.value.forEach((item, at) => {
      // `a, b and c`: the last two are joined by the word, those before by the comma.
      if (at > 0) write(msg(at === arg.value.length - 1 ? "list-and" : "list-comma"), tag, out);
      writeArg(item, tag, out);
    });
  } else if (arg.type === "Line") for (const piece of arg.value) writeArg(piece, tag, out);
  else out.push(arg);
}

function write(message: Message, tag: Language, out: Segment[]) {
  const bundle = bundles[tag].hasMessage(message.id) ? bundles[tag] : bundles.en;
  const words = bundle.getMessage(message.id)?.value;
  if (!words) {
    push(out, message.id);
    return;
  }
  const args = Object.values(message.args);
  const places = Object.fromEntries(
    Object.entries(message.args).map(([name, arg], at): [string, FluentVariable] => [
      name,
      arg.type === "Number" || arg.type === "Case" ? arg.value : `\uE000${at}\uE001`,
    ]),
  );
  // An argument that is missing shows by its name; the type check and the tests find it.
  const parts = bundle.formatPattern(words, places, []).split(PLACE);
  parts.forEach((part, at) => {
    if (at % 2 === 0) push(out, part);
    else writeArg(args[Number(part)], tag, out);
  });
}

/** The pieces of `message` in the language of the page, for places that show references as such. */
export function segments(message: Message, tag: Language = language()): Segment[] {
  const out: Segment[] = [];
  write(message, tag, out);
  return out;
}

/** The name entities show, by IRI; `null` for one not known (yet). */
let nameOf: (iri: string) => string | null = () => null;

/** Messages name entities by `by` from now on. */
export function nameEntitiesBy(by: (iri: string) => string | null): void {
  nameOf = by;
}

function joined(pieces: Segment[], entity: (iri: string) => string | null): string {
  return pieces
    .map(({ type, value }) => {
      if (type === "Entity") return entity(value) ?? `<${value}>`;
      return type === "Ontology" ? `<${value}>` : type === "Code" ? `\`${value}\`` : value;
    })
    .join("");
}

/** `message` as text without markup for the page, in its language: entities by the names they show, ontologies as IRIs
 *  in angle brackets, code in backticks. */
export function worded(message: Message, tag: Language = language()): string {
  return joined(segments(message, tag), nameOf);
}

/** As {@link worded}, with entities named by `entity`, `null` for one without a name. */
export function wordedBy(message: Message, entity: (iri: string) => string | null): string {
  return joined(segments(message), entity);
}

/** `message` as text for elsewhere (what is copied, the text of an error): with the IRIs of entities in angle brackets,
 *  as the core writes them. A name is one of this page and may be text of the user's files. */
export function withIris(message: Message, tag: Language = language()): string {
  return joined(segments(message, tag), () => null);
}

/** The words of the message `id` with its arguments, in the language of the page. */
export function t<K extends keyof Messages>(id: K, ...args: Args<K>): string {
  return worded(msg(id, ...args));
}

/** An argument whose place the page fills with an element (a badge, a bold name): {@link around} gives the text between
 *  such places. */
export const GAP = "\uE002";

/** The words of the message `id` as the pieces of text around its {@link GAP}s, one more than there are gaps. The gaps
 *  come in the same order in every language. */
export function around<K extends keyof Messages>(id: K, ...args: Args<K>): string[] {
  return t(id, ...args).split(GAP);
}
