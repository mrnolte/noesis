// Arrow keys through a list, entered from outside it as well.

import { afterEach, describe, expect, it } from "vitest";
import { arrowFocus } from "./keynav";

afterEach(() => {
  document.body.innerHTML = "";
});

function buttons(...names: string[]): HTMLButtonElement[] {
  return names.map((name) => {
    const button = document.createElement("button");
    button.textContent = name;
    document.body.append(button);
    return button;
  });
}

const key = (name: string) => new KeyboardEvent("keydown", { key: name, cancelable: true });

describe("arrowFocus", () => {
  it("arrows_go_round_the_list_at_its_ends", () => {
    const [a, b, c] = buttons("a", "b", "c");
    c.focus();
    expect(arrowFocus([a, b, c], key("ArrowDown"))).toBe(true);
    expect(document.activeElement).toBe(a);
    expect(arrowFocus([a, b, c], key("ArrowUp"))).toBe(true);
    expect(document.activeElement).toBe(c);
  });

  it("from_outside_the_list_down_goes_to_the_first_and_up_to_the_last", () => {
    const [a, b, c, outside] = buttons("a", "b", "c", "OK");
    outside.focus();
    arrowFocus([a, b, c], key("ArrowUp"));
    expect(document.activeElement).toBe(c);
    outside.focus();
    arrowFocus([a, b, c], key("ArrowDown"));
    expect(document.activeElement).toBe(a);
  });

  it("other_keys_are_left_alone", () => {
    const [a] = buttons("a");
    const event = key("Enter");
    expect(arrowFocus([a], event)).toBe(false);
    expect(event.defaultPrevented).toBe(false);
  });
});
