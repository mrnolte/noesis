// Answers that come back to a row field act only on what asked: a commit on the editing session it was made in, a
// list of value types on the opening of the popup that asked for it.

import { flushSync, tick } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import type { FieldError, ValueTypes } from "../api/bindings";
import FieldBox from "./FieldBox.svelte";
import ValueTypeTag from "./ValueTypeTag.svelte";
import { cleanUp, mountTest, unmountTest } from "../../test/helpers";
import { foreign } from "../i18n/i18n.svelte";

afterEach(() => cleanUp());

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((yes) => (resolve = yes));
  return { resolve, promise };
}

async function settle() {
  await tick();
  await new Promise((resolve) => setTimeout(resolve, 5));
  await tick();
}

function key(node: Element, name: string) {
  node.dispatchEvent(new KeyboardEvent("keydown", { key: name, bubbles: true, cancelable: true }));
}

const editor = () => document.querySelector<HTMLElement>("[contenteditable]");

describe("the keys of the value type", () => {
  const focused = () => document.activeElement?.textContent?.trim();
  async function mountTag(value: object) {
    const changes: unknown[] = [];
    const types = { revision: 1, languages: ["de", "en"], datatypes: [{ iri: "http://e/a", name: "xsd:a" }] };
    mountTest(ValueTypeTag, {
      target: document.body,
      props: { value, label: "x", editable: true, load: () => Promise.resolve(types), onchange: (next: unknown) => changes.push(next) } as never,
    });
    document.querySelector<HTMLElement>(".vtt button")!.click();
    await settle();
    return { changes, press: async (name: string) => (key(document.activeElement!, name), await settle()) };
  }

  it("left_and_right_pass_iri_and_none_without_a_change", async () => {
    const { changes, press } = await mountTag({ type: "Datatype", iri: "http://e/a" });
    expect(focused()).toBe("Datatype");
    const seen: unknown[] = [];
    for (let i = 0; i < 4; i++) {
      await press("ArrowRight");
      seen.push(focused());
    }
    expect(seen).toEqual(["IRI", "None", "Language", "Datatype"]);
    await press("ArrowLeft");
    expect(focused()).toBe("Language");
    expect(changes).toEqual([]);
    expect(document.querySelector('[role="tablist"]')).not.toBeNull();
  });

  it("up_and_down_go_through_the_list_and_enter_takes_the_entry", async () => {
    const { changes, press } = await mountTag({ type: "Language", tag: "en" });
    await press("ArrowDown");
    // From the segments to the entry in force.
    expect(focused()).toMatch(/^en/);
    await press("ArrowUp");
    expect(focused()).toMatch(/^de/);
    await press("ArrowRight");
    expect(focused()).toBe("Datatype");
    await press("ArrowDown");
    expect(focused()).toBe("xsd:a");
    expect(changes).toEqual([]);
    (document.activeElement as HTMLElement).click();
    expect(changes).toEqual([{ type: "Datatype", iri: "http://e/a" }]);
  });

  it("the_arrows_in_the_field_for_another_language_stay_its_own", async () => {
    const { press } = await mountTag({ type: "Language", tag: "en" });
    const field = document.querySelector<HTMLInputElement>(".other input")!;
    field.focus();
    for (const name of ["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"]) await press(name);
    expect(document.activeElement).toBe(field);
  });

  it("escape_leaves_the_value_type_as_it_is", async () => {
    const { changes, press } = await mountTag({ type: "Language", tag: "en" });
    await press("ArrowRight");
    await press("Escape");
    expect(document.querySelector('[role="tablist"]')).toBeNull();
    expect(changes).toEqual([]);
  });
});

describe("answers to row fields", () => {
  it("a_successful_commit_preserves_text_entered_while_waiting", async () => {
    const pending = deferred<FieldError | null>();
    const sent: string[] = [];
    mountTest(FieldBox, {
      target: document.body,
      props: {
        editing: true, text: "old", editable: true, label: "Value",
        onopen: () => ({ doc: null, commit: (text: string) => (sent.push(text), pending.promise) }),
      },
    });
    await settle();
    const box = editor()!;
    box.textContent = "first";
    key(box, "Enter");
    await tick();
    box.textContent = "first plus more";
    box.dispatchEvent(new Event("input", { bubbles: true }));
    pending.resolve(null);
    await settle();
    expect(sent).toEqual(["first"]);
    expect(editor()?.textContent).toBe("first plus more");
  });

  it("a_rejection_does_not_mark_text_typed_after_submit_as_invalid", async () => {
    const pending = deferred<FieldError | null>();
    mountTest(FieldBox, {
      target: document.body,
      props: { editing: true, text: "old", editable: true, label: "Value", onopen: () => ({ doc: null, commit: () => pending.promise }) },
    });
    await settle();
    const box = editor()!;
    box.textContent = "bad";
    key(box, "Enter");
    await tick();
    box.textContent = "corrected";
    box.dispatchEvent(new Event("input", { bubbles: true }));
    pending.resolve({ message: foreign("Invalid first value"), part: "Text", range: null });
    await settle();
    expect(editor()?.textContent).toBe("corrected");
    expect(editor()?.getAttribute("aria-invalid")).toBe("false");
  });

  it("text_typed_while_waiting_goes_out_after_the_field_was_left", async () => {
    const answers = [deferred<FieldError | null>(), deferred<FieldError | null>()];
    const sent: string[] = [];
    mountTest(FieldBox, {
      target: document.body,
      props: { editing: true, text: "old", editable: true, label: "Value", onopen: () => ({ doc: null, commit: (text: string) => (sent.push(text), answers[sent.length - 1].promise) }) },
    });
    await settle();
    const box = editor()!;
    box.textContent = "first";
    key(box, "Enter");
    await tick();
    box.textContent = "second";
    box.blur();
    answers[0].resolve(null);
    await settle();
    expect(sent).toEqual(["first", "second"]);
    answers[1].resolve(null);
    await settle();
    expect(editor()).toBeNull();
  });

  it("typing_back_to_the_first_text_while_waiting_is_a_change_again", async () => {
    const answers = [deferred<FieldError | null>(), deferred<FieldError | null>()];
    const sent: string[] = [];
    mountTest(FieldBox, {
      target: document.body,
      props: { editing: true, text: "old", editable: true, label: "Value", onopen: () => ({ doc: null, commit: (text: string) => (sent.push(text), answers[sent.length - 1].promise) }) },
    });
    await settle();
    const box = editor()!;
    box.textContent = "new";
    key(box, "Enter");
    await tick();
    box.textContent = "old";
    box.blur();
    answers[0].resolve(null);
    await settle();
    expect(sent).toEqual(["new", "old"]);
  });

  it("a_commit_answered_after_cancel_leaves_the_editing_begun_since_open", async () => {
    const pending = deferred<FieldError | null>();
    const drafts: string[] = [];
    mountTest(FieldBox, {
      target: document.body,
      props: { editing: true, text: "old", editable: true, label: "Value", onopen: () => ({ doc: null, commit: (text: string) => (drafts.push(text), pending.promise) }) },
    });
    await settle();
    editor()!.textContent = "first";
    key(editor()!, "Enter");
    await settle();
    key(editor()!, "Escape");
    await settle();
    document.querySelector<HTMLElement>(".fb")!.click();
    await settle();
    editor()!.textContent = "second";
    pending.resolve(null);
    await settle();
    expect(drafts).toEqual(["first"]);
    expect(editor()?.textContent).toBe("second");
  });

  it("a_commit_failing_after_cancel_shows_no_error_in_the_new_editing", async () => {
    const pending = deferred<FieldError | null>();
    const drafts: string[] = [];
    mountTest(FieldBox, {
      target: document.body,
      props: { editing: true, text: "old", editable: true, label: "Value", onopen: () => ({ doc: null, commit: (text: string) => (drafts.push(text), pending.promise) }) },
    });
    await settle();
    editor()!.textContent = "first";
    key(editor()!, "Enter");
    await settle();
    key(editor()!, "Escape");
    await settle();
    document.querySelector<HTMLElement>(".fb")!.click();
    await settle();
    pending.resolve({ message: foreign("Not a value"), range: null, part: "Text" });
    await settle();
    expect(editor()?.getAttribute("aria-invalid")).toBe("false");
    // The new session commits on its own, not held up by the commit of the old one.
    editor()!.textContent = "second";
    key(editor()!, "Enter");
    await settle();
    expect(drafts).toEqual(["first", "second"]);
  });

  it("a_commit_answered_after_unmount_does_nothing", async () => {
    const pending = deferred<FieldError | null>();
    let editing = true;
    const field = mountTest(FieldBox, {
      target: document.body,
      props: {
        get editing() {
          return editing;
        },
        set editing(on: boolean) {
          editing = on;
        },
        text: "old",
        editable: true,
        label: "Value",
        onopen: () => ({ doc: null, commit: () => pending.promise }),
      },
    });
    await settle();
    editor()!.textContent = "first";
    key(editor()!, "Enter");
    await settle();
    await unmountTest(field);
    pending.resolve(null);
    await settle();
    expect(editing).toBe(true);
  });

  it("value_types_of_an_earlier_opening_do_not_replace_those_of_the_open_popup", async () => {
    const old = deferred<ValueTypes | null>();
    let count = 0;
    mountTest(ValueTypeTag, {
      target: document.body,
      props: {
        value: { type: "Language", tag: "en" },
        label: "@en",
        editable: true,
        load: () => (++count === 1 ? old.promise : Promise.resolve({ revision: 4, languages: ["de"], datatypes: [] })),
        onchange: () => {},
      },
    });
    const button = document.querySelector<HTMLButtonElement>(".tag")!;
    button.click();
    await settle();
    document.querySelector<HTMLElement>(".anchored .back")!.click();
    await settle();
    button.click();
    await settle();
    expect(document.querySelector(".topt")?.textContent).toContain("de");
    old.resolve({ revision: 4, languages: ["fr"], datatypes: [] });
    await settle();
    flushSync();
    expect(document.querySelector(".topt")?.textContent).toContain("de");
    expect(document.querySelector(".topt")?.textContent).not.toContain("fr");
  });
});
