import { describe, expect, it } from "vitest";
import { fileName, isAbsolute, parentOf, partsOf, stemOf, toldApart } from "./paths";

describe("paths", () => {
  it("file_name_is_the_last_part_on_every_platform", () => {
    expect(fileName("/work/acme-mfg")).toBe("acme-mfg");
    expect(fileName("C:\\Work\\pizza.owl")).toBe("pizza.owl");
    expect(fileName("C:/Work/pizza.owl")).toBe("pizza.owl");
    expect(fileName("docs/notes.md")).toBe("notes.md");
    expect(fileName("notes.md")).toBe("notes.md");
    expect(fileName("/work/go/")).toBe("go");
    expect(fileName("C:\\Work\\go\\\\")).toBe("go");
    expect(fileName("\\\\server\\share\\onto\\a.ttl")).toBe("a.ttl");
    expect(fileName("ontologies/𝔸𝔹.ttl")).toBe("𝔸𝔹.ttl");
  });

  it("file_name_of_a_root_or_nothing_is_itself", () => {
    expect(fileName("")).toBe("");
    expect(fileName("/")).toBe("/");
    expect(fileName("C:\\")).toBe("C:\\");
    expect(fileName("\\\\server\\share\\")).toBe("\\\\server\\share\\");
  });

  it("parent_keeps_the_root_and_drops_trailing_separators", () => {
    expect(parentOf("docs/notes.md")).toBe("docs");
    expect(parentOf("notes.md")).toBe("");
    expect(parentOf("")).toBe("");
    expect(parentOf("a/b/")).toBe("a");
    expect(parentOf("C:\\Work\\pizza.owl")).toBe("C:\\Work");
    expect(parentOf("C:\\pizza.owl")).toBe("C:\\");
    expect(parentOf("C:\\")).toBe("C:\\");
    expect(parentOf("/pizza.owl")).toBe("/");
    expect(parentOf("/")).toBe("/");
    expect(parentOf("\\\\server\\share\\a.ttl")).toBe("\\\\server\\share\\");
    expect(parentOf("\\\\server\\share\\onto\\a.ttl")).toBe("\\\\server\\share\\onto");
  });

  it("absolute_paths_start_at_a_root", () => {
    expect(isAbsolute("C:\\Work\\a.ttl")).toBe(true);
    expect(isAbsolute("C:/Work/a.ttl")).toBe(true);
    expect(isAbsolute("/work/a.ttl")).toBe(true);
    expect(isAbsolute("\\\\server\\share\\a.ttl")).toBe(true);
    expect(isAbsolute("docs/a.ttl")).toBe(false);
    expect(isAbsolute("a.ttl")).toBe(false);
    expect(isAbsolute("")).toBe(false);
    expect(isAbsolute("x:notes.md")).toBe(false);
  });

  it("stem_drops_only_the_last_extension", () => {
    expect(stemOf("imports/bfo-core.owl")).toBe("bfo-core");
    expect(stemOf("C:\\Work\\pizza.v2.owl")).toBe("pizza.v2");
    expect(stemOf("README")).toBe("README");
    expect(stemOf(".hidden")).toBe(".hidden");
    expect(stemOf("onto.d/a.ttl")).toBe("a");
    expect(stemOf("a.")).toBe("a");
  });

  it("a_key_in_the_project_splits_only_at_slashes", () => {
    expect(fileName("odd/a\\b.ttl")).toBe("a\\b.ttl");
    expect(parentOf("a\\b.ttl")).toBe("");
    expect(partsOf("odd/a\\b.ttl")).toEqual(["odd", "a\\b.ttl"]);
  });

  it("parts_leave_out_the_root_and_empty_parts", () => {
    expect(partsOf("C:\\Work\\\\onto/a.ttl")).toEqual(["Work", "onto", "a.ttl"]);
    expect(partsOf("/work/a.ttl/")).toEqual(["work", "a.ttl"]);
    expect(partsOf("\\\\server\\share\\a.ttl")).toEqual(["a.ttl"]);
    expect(partsOf("")).toEqual([]);
  });

  it("names_have_the_least_of_their_paths_that_tells_them_apart", () => {
    expect(toldApart(["/a/bfo-core.owl", "/a/bfo-2020.owl"])).toEqual(["bfo-core", "bfo-2020"]);
    expect(toldApart(["/p/one/x.ttl", "/p/two/x.ttl"])).toEqual(["one/x", "two/x"]);
    // The ending counts where only it differs.
    expect(toldApart(["/p/x.omn", "/p/x.ttl"])).toEqual(["x.omn", "x.ttl"]);
    expect(toldApart(["/p/a/x.omn", "/p/a/x.ttl", "/p/b/x.ttl"])).toEqual(["x.omn", "a/x.ttl", "b/x"]);
    expect(toldApart(["one/x.ttl", "two/x.ttl", "y.ttl"], true)).toEqual(["one/x.ttl", "two/x.ttl", "y.ttl"]);
  });

  it("different_paths_have_different_names", () => {
    const paths = ["x.ttl", "x.omn", "b/x.ttl", "b/x.omn", "/p/b/x.ttl", "/x.ttl", "C:\\o\\a.ttl", "D:\\o\\a.ttl", "D:\\o\\a", "\\\\s\\t\\o\\a.ttl", "a"];
    for (let some = 1; some < 2 ** paths.length; some++) {
      const chosen = paths.filter((_, i) => some & (1 << i));
      for (const [given, whole] of [[chosen, false], [chosen, true], [[...chosen, chosen[0]], false]] as const) {
        const names = toldApart([...given], whole);
        if (new Set(names).size !== chosen.length) expect.fail(`${chosen.join(", ")}: ${names.join(", ")}`);
      }
    }
    expect(toldApart(["C:\\o\\a.ttl", "D:\\o\\a.ttl"])).toEqual(["C:\\o\\a.ttl", "D:\\o\\a.ttl"]);
    expect(toldApart(["/p/x.ttl", "/p/x.ttl"])).toEqual(["p/x", "p/x"]);
  });
});
