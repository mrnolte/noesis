import { flushSync } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import Hit from "./Hit.svelte";
import { hitRange } from "./hit";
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
  });
});
