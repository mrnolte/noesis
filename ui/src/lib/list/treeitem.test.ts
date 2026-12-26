import { expect, test } from "vitest";
import { placesOf, treeItem } from "./treeitem";

test("a_row_has_its_place_among_the_rows_under_the_same_one", () => {
  const places = placesOf([
    { key: "a", parent: null },
    { key: "a1", parent: "a" },
    { key: "a2", parent: "a" },
    { key: "b", parent: null },
    { key: "b1", parent: "b" },
  ]);
  expect(places.get("a")).toEqual({ at: 1, of: 2 });
  expect(places.get("a2")).toEqual({ at: 2, of: 2 });
  expect(places.get("b")).toEqual({ at: 2, of: 2 });
  expect(places.get("b1")).toEqual({ at: 1, of: 1 });
});

test("the_id_of_a_row_is_one_word_and_its_own_in_the_page", () => {
  const id = (tree: string, key: string) => treeItem(tree, key, { level: 1, selected: false }).id;
  expect(id("s1", "f:my files/Größe 😀.ttl")).not.toMatch(/\s/);
  expect(id("s1", "a b")).not.toBe(id("s1", "a-b"));
  expect(id("s1", "a")).not.toBe(id("s2", "a"));
});
