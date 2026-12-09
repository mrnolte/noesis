import { describe, expect, it } from "vitest";
import { shortcutLetter } from "./keys";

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
