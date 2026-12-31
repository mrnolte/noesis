import { flushSync } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import Hit from "./Hit.svelte";
import type { TokenDto } from "../api/bindings";
import { foreign } from "../i18n/i18n.svelte";
import type { Segment } from "../i18n/i18n.svelte";
import Message from "../problems/Message.svelte";
import Tokens from "../row/Tokens.svelte";
import { hitRange, hitRanges } from "./hit";
import { cleanUp, mountTest } from "../../test/helpers";

afterEach(() => cleanUp());

describe("the mark of a filter text", () => {
  it("marks_the_characters_of_the_name_whatever_their_length_in_lower_case", () => {
    for (const [text, query, marked] of [
      ["İA", "A", "A"],
      ["İA😀", "A", "A"],
      ["😀İA", " a ", "A"],
      ["İA", "i", "İ"],
      ["ΟΔΟΣ", "οδος", "ΟΔΟΣ"],
      ["a😀b", "😀", "😀"],
      ["Machine", "chi", "chi"],
    ] as const) {
      mountTest(Hit, { target: document.body, props: { text, query } });
      flushSync();
      expect(document.querySelector("mark")?.textContent, `${query} in ${text}`).toBe(marked);
      expect(document.body.textContent).toBe(text);
      cleanUp();
      document.body.innerHTML = "";
    }
  });

  it("no_mark_without_a_match_or_a_text", () => {
    expect(hitRange("Machine", "x")).toBeNull();
    expect(hitRange("Machine", "  ")).toBeNull();
    expect(hitRange("", "a")).toBeNull();
    expect(hitRanges(["Mac", "hine"], " ")).toEqual([null, null]);
    expect(hitRanges([], "a")).toEqual([]);
  });

  const marked = () => [...document.querySelectorAll("mark")].map((mark) => mark.textContent);

  it("a_hit_across_parts_of_a_message_is_highlighted", () => {
    const pieces: Segment[] = [
      { type: "Text", value: "The class " },
      { type: "Entity", value: "https://example.org/a#Machine" },
      { type: "Text", value: " has no comment in " },
      { type: "File", value: "/p/ontologies/mfg.ttl" },
    ];
    const shown = "The class Machine has no comment in mfg.ttl";
    for (const [query, marks] of [
      ["class mach", ["class ", "Mach"]],
      ["S MACHINE H", ["s ", "Machine", " h"]],
      ["machine", ["Machine"]],
      ["in mfg", ["in ", "mfg"]],
      // What the filter found in what does not show: the whole address, the folder.
      ["example.org", []],
      ["ontologies", []],
      ["", []],
    ] as const) {
      mountTest(Message, { target: document.body, props: { text: pieces, query } });
      flushSync();
      expect(marked(), query).toEqual(marks);
      expect(document.body.textContent).toBe(shown);
      // The names stay references.
      expect(document.querySelector("[data-ref]")?.textContent).toBe("Machine");
      cleanUp();
      document.body.innerHTML = "";
    }
    mountTest(Message, { target: document.body, props: { text: foreign("İA😀 no"), query: "a😀" } });
    flushSync();
    expect(marked()).toEqual(["A😀"]);
  });

  it("a_hit_across_the_tokens_of_an_axiom_is_highlighted", () => {
    const tokens = [
      { type: "Entity", text: "Machine", iri: "http://e/Machine", kind: "Class" },
      { type: "Space", text: " " },
      { type: "Keyword", text: "SubClassOf" },
    ] as TokenDto[];
    mountTest(Tokens, { target: document.body, props: { tokens, query: "chine sub" } });
    flushSync();
    expect(marked()).toEqual(["chine", " ", "Sub"]);
    expect(document.body.textContent).toBe("Machine SubClassOf");
  });
});
