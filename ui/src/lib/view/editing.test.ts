// Which item takes the focus when the one that had it goes.

import { describe, expect, it } from "vitest";
import { mfgView } from "../fixtures";
import { Editing, successor } from "./editing.svelte";
import { flatten, folding, type Item } from "./flatten";
import { arrangeOntology } from "./model";

const items = (): Item[] => flatten(arrangeOntology(mfgView()), folding(), false);
const without = (list: Item[], ...keys: string[]) => list.filter((it) => !keys.includes(it.key));

describe("successor", () => {
  const all = items();
  const prefixes = all.filter((it) => it.key.startsWith("p:")).map((it) => it.key);

  it("an_item_that_stays_keeps_the_focus", () => {
    expect(successor("p:bfo", all, all, "p:")).toBe("p:bfo");
  });

  it("the_next_row_of_the_group_follows_else_the_one_before", () => {
    const [first, second] = prefixes;
    expect(successor(first, all, without(all, first), null)).toBe(second);
    const last = prefixes.at(-1)!;
    const at = all.findIndex((it) => it.key === last);
    expect(successor(last, all, without(all, last), null)).toBe(all[at - 1].key);
  });

  it("a_row_with_another_key_in_its_group_is_the_same_row", () => {
    const at = all.findIndex((it) => it.key === "p:bfo");
    const renamed = all.with(at, { ...all[at], key: "p:other" } as Item);
    expect(successor("p:bfo", all, renamed, null)).toBe("p:other");
  });

  it("nothing_left_gives_nothing", () => {
    expect(successor("p:bfo", all, [], null)).toBeNull();
    expect(successor("unknown", all, all, null)).toBeNull();
  });
});

describe("editing", () => {
  it("a_field_that_ends_leaves_the_one_that_began_since", () => {
    const editing = new Editing();
    editing.open("a:x");
    expect(editing.opening("a:x")).toBe(true);
    editing.set("a:x", "property", true);
    expect(editing.opening("a:x")).toBe(false);
    editing.set("a:x", "value", true);
    editing.set("a:x", "property", false);
    expect(editing.is("a:x", "value")).toBe(true);
    expect(editing.row).toBe("a:x");
  });
});
