import { describe, expect, it } from "vitest";
import { plainEnter, shortcutLetter, tabKey } from "./keys";

const key = (key: string, code: string, init: KeyboardEventInit = {}) => new KeyboardEvent("keydown", { key, code, ...init });

describe("shortcut letters", () => {
  it("the_letter_a_key_types_counts_whatever_its_case", () => {
    expect(shortcutLetter(key("z", "KeyZ"))).toBe("z");
    expect(shortcutLetter(key("Z", "KeyZ", { shiftKey: true }))).toBe("z");
    // Caps Lock: upper case without Shift.
    expect(shortcutLetter(key("Z", "KeyZ"))).toBe("z");
  });

  it("a_layout_with_latin_letters_keeps_its_letters", () => {
    // AZERTY: Z is where QWERTY has W, and W where it has Z.
    expect(shortcutLetter(key("z", "KeyW"))).toBe("z");
    expect(shortcutLetter(key("w", "KeyZ"))).toBe("w");
  });

  it("a_layout_without_latin_letters_takes_the_letter_at_its_place", () => {
    expect(shortcutLetter(key("я", "KeyZ"))).toBe("z");
    // A dead key or a character from Alt: the place as well.
    expect(shortcutLetter(key("Dead", "KeyE", { altKey: true }))).toBe("e");
  });

  it("a_character_being_typed_is_no_shortcut", () => {
    const altGr = key("€", "KeyE", { ctrlKey: true, altKey: true, modifierAltGraph: true } as KeyboardEventInit);
    expect(shortcutLetter(altGr)).toBeNull();
    expect(shortcutLetter(key("Process", "KeyA", { isComposing: true }))).toBeNull();
  });

  it("other_keys_have_no_letter", () => {
    expect(shortcutLetter(key("F4", "F4"))).toBeNull();
    expect(shortcutLetter(key("1", "Digit1"))).toBeNull();
    expect(shortcutLetter(key("Tab", "Tab"))).toBeNull();
  });
});

/** Node's `fs`: the UI has no Node types. */
const fs = (globalThis as unknown as { process: { getBuiltinModule(id: string): unknown } }).process.getBuiltinModule("node:fs") as {
  readFileSync(path: string, encoding: "utf8"): string;
  readdirSync(path: string, options: { recursive: true; encoding: "utf8" }): string[];
};

/** The files that ask for a key by what `asks` matches. */
const asking = (asks: RegExp) =>
  fs
    .readdirSync("src", { recursive: true, encoding: "utf8" })
    .map((path) => path.replaceAll("\\", "/"))
    .filter((path) => /\.(ts|svelte)$/.test(path) && !/\.(test|scene)\.ts$/.test(path))
    .filter((path) => asks.test(fs.readFileSync(`src/${path}`, "utf8")))
    .sort();

describe("enter", () => {
  it("enter_with_another_key_is_no_plain_enter", () => {
    expect(plainEnter(key("Enter", "Enter"))).toBe(true);
    expect(plainEnter(key("Enter", "NumpadEnter"))).toBe(true);
    for (const more of [{ altKey: true }, { ctrlKey: true }, { metaKey: true }, { shiftKey: true }]) {
      expect(plainEnter(key("Enter", "Enter", more))).toBe(false);
    }
    expect(plainEnter(key(" ", "Space"))).toBe(false);
  });

  it("only_places_with_a_meaning_for_other_keys_ask_for_enter_by_its_name", () => {
    // Each says itself which other keys it takes: a new place uses `plainEnter`.
    expect(asking(/\.key\s*[!=]==?\s*["'`]Enter|case\s+["'`]Enter["'`]/)).toEqual([
      "lib/drag/Splitter.svelte",
      "lib/popup/ContextPopup.svelte",
      "lib/problems/ProblemArea.svelte",
      "lib/row/FieldBox.svelte",
      "lib/shell/keys.ts",
      "lib/tools/treekeys.ts",
      "lib/view/stops.ts",
    ]);
  });
});

describe("tab key", () => {
  it("shift_tab_is_the_tab_key_under_every_name", () => {
    expect(tabKey(key("Tab", "Tab"))).toBe(true);
    expect(tabKey(key("Unidentified", "Tab", { shiftKey: true }))).toBe(true);
    expect(tabKey(key("Unidentified", "Fn"))).toBe(false);
    // Another key a layout puts there.
    expect(tabKey(key("Escape", "Tab"))).toBe(false);
  });

  it("no_other_file_asks_for_the_tab_key_by_its_name", () => {
    expect(asking(/\.key\s*[!=]==?\s*["'`]Tab|case\s+["'`]Tab["'`]/)).toEqual(["lib/shell/keys.ts"]);
  });
});
