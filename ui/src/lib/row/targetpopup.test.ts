// The target popup takes a typed name only as the core read that very text: while a changed text is being read, OK
// stays off, and the name read for an earlier text is shown but not applied.

import { mockIPC } from "@tauri-apps/api/mocks";
import { flushSync } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import TargetPopup from "./TargetPopup.svelte";
import { cleanUp, mountTest, until } from "../../test/helpers";

afterEach(() => cleanUp());

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((yes) => (resolve = yes));
  return { resolve, promise };
}

function mountPopup(read: (text: string) => Promise<string> | string, current: string[] = [], found: (string[] | null)[] = []) {
  const asked: string[] = [];
  mockIPC((cmd, args) => {
    if (cmd !== "read_language_target") return null;
    const text = (args as { text: string }).text;
    asked.push(text);
    return read(text);
  });
  const applied: string[][] = [];
  const expected: string[][] = [];
  const state = { closed: false };
  const anchor = document.createElement("button");
  document.body.append(anchor);
  mountTest(TargetPopup, { target: document.body, props: { heading: "Target", current, anchor, onapply: async (t: string[], e: string[]) => {
        applied.push(t);
        expected.push(e);
        return found.shift() ?? null;
      }, onclose: () => (state.closed = true) } });
  const input = document.querySelector<HTMLInputElement>('[role="dialog"] .in');
  if (!input) throw new Error("no field");
  const type = (text: string) => {
    input.value = text;
    input.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
  };
  const ok = () => document.querySelector<HTMLButtonElement>('[role="dialog"] .btn.pri');
  return { asked, applied, expected, state, input, type, ok };
}

describe("target popup", () => {
  it("targets_changed_before_the_write_join_the_choice_and_need_confirmation", async () => {
    // EL and ALC when it opened; meanwhile EL went, RL and SHIQ came.
    const popup = mountPopup((text) => text, ["EL", "ALC"], [["RL", "SHIQ"], null]);
    await until(() => popup.ok()?.disabled === false);
    document.querySelectorAll<HTMLButtonElement>('[role="dialog"] .mi')[2].click();
    flushSync();
    popup.ok()?.click();
    await until(() => document.querySelector('[role="dialog"] .changed') !== null);
    expect(popup.state.closed).toBe(false);
    expect(popup.applied).toEqual([["EL", "QL", "ALC"]]);
    await until(() => popup.ok()?.disabled === false);
    popup.ok()?.click();
    await until(() => popup.state.closed);
    expect(popup.applied[1]).toEqual(["QL", "RL", "SHIQ"]);
    expect(popup.expected).toEqual([["EL", "ALC"], ["RL", "SHIQ"]]);
  });

  it("only_enter_alone_applies_the_targets", async () => {
    const popup = mountPopup((text) => text);
    popup.type("ALC");
    await until(() => popup.ok()?.disabled === false);
    const enter = (more: KeyboardEventInit) => popup.input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true, ...more }));
    enter({ altKey: true });
    enter({ ctrlKey: true });
    expect(popup.applied).toEqual([]);
    enter({});
    await until(() => popup.state.closed);
    expect(popup.applied).toEqual([["ALC"]]);
  });

  it("a_name_typed_stays_when_another_one_is_set_elsewhere", async () => {
    const popup = mountPopup((text) => text, ["ALC"], [["SHIQ"], null]);
    popup.type("ALCI");
    await until(() => popup.ok()?.disabled === false);
    popup.ok()?.click();
    await until(() => document.querySelector('[role="dialog"] .changed') !== null);
    expect(popup.input.value).toBe("ALCI");
    popup.ok()?.click();
    await until(() => popup.state.closed);
    expect(popup.applied[1]).toEqual(["ALCI"]);
  });

  it("a_name_being_read_again_cannot_be_applied_with_the_earlier_answer", async () => {
    const later = deferred<string>();
    const popup = mountPopup((text) => (text === "ALC" ? "ALC" : later.promise));
    popup.type("ALC");
    await until(() => popup.ok()?.disabled === false);
    popup.type("SHIQ");
    await until(() => popup.asked.includes("SHIQ"));
    expect(popup.ok()?.disabled).toBe(true);
    // The earlier answer stays visible while the new text is read.
    expect(document.querySelector('[role="dialog"] .read')?.textContent).toBe("ALC");
    popup.ok()?.click();
    popup.input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    expect(popup.applied).toEqual([]);
    later.resolve("SHIQ");
    await until(() => popup.ok()?.disabled === false);
    popup.ok()?.click();
    expect(popup.applied).toEqual([["SHIQ"]]);
  });

  it("the_name_set_before_is_read_on_opening_and_then_applies", async () => {
    const popup = mountPopup((text) => text, ["EL", "ALC"]);
    expect(popup.input.value).toBe("ALC");
    await until(() => popup.ok()?.disabled === false);
    expect(popup.asked).toEqual(["ALC"]);
    popup.type("SHIQ");
    await until(() => popup.ok()?.disabled === false && popup.asked.includes("SHIQ"));
    popup.ok()?.click();
    expect(popup.applied).toEqual([["EL", "SHIQ"]]);
  });

  it("a_name_typed_back_to_the_one_read_is_applied_without_the_answer_of_the_text_between", async () => {
    const between = deferred<string>();
    const popup = mountPopup((text) => (text === "ALCX" ? between.promise : text));
    popup.type("ALC");
    await until(() => popup.ok()?.disabled === false);
    popup.type("ALCX");
    await until(() => popup.asked.includes("ALCX"));
    popup.type("ALC");
    await until(() => popup.ok()?.disabled === false);
    // The answer for the text between comes late and changes nothing.
    between.resolve("ALCX");
    await new Promise((resolve) => setTimeout(resolve, 20));
    popup.ok()?.click();
    expect(popup.applied).toEqual([["ALC"]]);
  });
});
