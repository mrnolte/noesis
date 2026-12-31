import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { createRawSnippet, flushSync } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import Dialog from "./Dialog.svelte";
import ViewHost from "./ViewHost.svelte";
import { Workspace } from "./workspace.svelte";
import { cleanUp, mountTest, unmountTest } from "../../test/helpers";
import { foreign } from "../i18n/i18n.svelte";

afterEach(() => cleanUp());

const html = (markup: string) => createRawSnippet(() => ({ render: () => markup }));

function dialog(footer: string, content = "<p>Text</p>") {
  return mountTest(Dialog, { target: document.body, props: { title: "Delete", onclose: () => {}, children: html(content), footer: html(footer) } });
}

const tab = (target: Element, shiftKey = false, key = "Tab") => {
  const event = new KeyboardEvent("keydown", { key, code: "Tab", shiftKey, bubbles: true, cancelable: true });
  target.dispatchEvent(event);
  return event;
};

describe("dialog focus", () => {
  it("a_disabled_primary_leaves_the_focus_to_the_first_button_that_can_take_it", () => {
    const before = document.createElement("button");
    document.body.append(before);
    before.focus();
    dialog('<span><button type="button" class="btn">Cancel</button><button type="button" class="btn pri" disabled>Delete</button></span>');
    flushSync();
    expect(document.activeElement?.textContent).toBe("Cancel");
  });

  it("without_a_button_that_can_take_the_focus_the_frame_takes_it", () => {
    dialog('<span><button type="button" class="btn pri" disabled>Delete</button></span>');
    flushSync();
    expect(document.activeElement?.getAttribute("role")).toBe("dialog");
  });

  it("an_input_takes_the_focus_before_the_other_buttons_when_the_primary_is_disabled", () => {
    dialog('<span><button type="button" class="btn">Cancel</button><button type="button" class="btn pri" disabled>Create</button></span>', "<input aria-label='Name'>");
    flushSync();
    expect(document.activeElement?.getAttribute("aria-label")).toBe("Name");
  });

  it("an_enabled_primary_takes_the_focus", () => {
    dialog('<span><button type="button" class="btn">Cancel</button><button type="button" class="btn pri">Delete</button></span>', "<input aria-label='Name'>");
    flushSync();
    expect(document.activeElement?.textContent).toBe("Delete");
  });

  it("only_enter_alone_answers_a_dialog", () => {
    const onsubmit = vi.fn();
    mountTest(Dialog, { target: document.body, props: { title: "Rename", onclose: () => {}, onsubmit, children: html("<input>"), footer: html("<span></span>") } });
    flushSync();
    const enter = (more: KeyboardEventInit) => document.querySelector("input")!.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true, ...more }));
    for (const more of [{ altKey: true }, { ctrlKey: true }, { metaKey: true }, { shiftKey: true }]) enter(more);
    expect(onsubmit).not.toHaveBeenCalled();
    enter({});
    expect(onsubmit).toHaveBeenCalledOnce();
  });

  it("shift_tab_that_the_system_calls_unidentified_stays_in_the_dialog", () => {
    dialog('<span><button type="button" class="btn">Cancel</button><button type="button" class="btn pri">Delete</button></span>');
    flushSync();
    const close = document.querySelector<HTMLButtonElement>('.dlg [aria-label="Close"]')!;
    close.focus();
    expect(tab(close, true, "Unidentified").defaultPrevented).toBe(true);
    expect(document.activeElement?.textContent).toBe("Delete");
  });

  it("tab_stays_in_the_dialog", () => {
    dialog('<span><button type="button" class="btn">Cancel</button><button type="button" class="btn pri">Delete</button></span>');
    flushSync();
    const close = document.querySelector<HTMLButtonElement>('.dlg [aria-label="Close"]')!;
    const primary = document.querySelector<HTMLButtonElement>(".dlg .pri")!;
    // From the last to the first and back; inside, Tab is the browser's.
    primary.focus();
    expect(tab(primary).defaultPrevented).toBe(true);
    expect(document.activeElement).toBe(close);
    expect(tab(close, true).defaultPrevented).toBe(true);
    expect(document.activeElement).toBe(primary);
    close.focus();
    expect(tab(close).defaultPrevented).toBe(false);
  });

  it("the_background_is_inert_while_the_dialog_is_open", async () => {
    const app = document.createElement("main");
    const host = document.createElement("div");
    document.body.append(app, host);
    const already = document.createElement("aside");
    already.setAttribute("inert", "");
    document.body.append(already);
    const shown = mountTest(Dialog, { target: host, props: { title: "Delete", onclose: () => {}, children: html("<p>Text</p>"), footer: html("<span></span>") } });
    flushSync();
    expect(app.hasAttribute("inert")).toBe(true);
    expect(host.hasAttribute("inert")).toBe(false);
    await unmountTest(shown);
    expect(app.hasAttribute("inert")).toBe(false);
    // What was inert before stays so.
    expect(already.hasAttribute("inert")).toBe(true);
  });

  it("the_background_stays_inert_until_the_last_of_two_dialogs_closes_in_any_order", async () => {
    const app = document.createElement("main");
    const one = document.createElement("div");
    const two = document.createElement("div");
    document.body.append(app, one, two);
    const props = { title: "D", onclose: () => {}, children: html("<p>Text</p>"), footer: html("<span></span>") };
    const first = mountTest(Dialog, { target: one, props });
    const second = mountTest(Dialog, { target: two, props });
    flushSync();
    // The first one is behind the second.
    expect(one.hasAttribute("inert")).toBe(true);
    await unmountTest(first);
    expect(app.hasAttribute("inert")).toBe(true);
    await unmountTest(second);
    expect(app.hasAttribute("inert")).toBe(false);
    expect(one.hasAttribute("inert")).toBe(false);
  });

  it("messages_stay_usable_above_a_dialog", () => {
    const messages = document.createElement("div");
    messages.setAttribute("data-over-modal", "");
    const host = document.createElement("div");
    document.body.append(messages, host);
    mountTest(Dialog, { target: host, props: { title: "D", onclose: () => {}, children: html("<p>Text</p>"), footer: html("<span></span>") } });
    flushSync();
    expect(messages.hasAttribute("inert")).toBe(false);
  });

  it("tab_goes_round_past_what_it_cannot_reach", () => {
    dialog('<span><button type="button" class="btn pri">Delete</button><button type="button" class="btn" hidden>Hidden</button><input type="hidden"></span>');
    flushSync();
    const close = document.querySelector<HTMLButtonElement>('.dlg [aria-label="Close"]')!;
    const primary = document.querySelector<HTMLButtonElement>(".dlg .pri")!;
    primary.focus();
    expect(tab(primary).defaultPrevented).toBe(true);
    expect(document.activeElement).toBe(close);
  });
});

describe("dialogs and the keys of the window", () => {
  it("the_keys_of_the_window_wait_while_a_dialog_is_open", async () => {
    const keys = vi.fn();
    mockIPC((cmd) => (cmd === "undo" ? keys() : null), { shouldMockEvents: true });
    mockWindows("main");
    const ws = new Workspace();
    // Something to undo, as the core reports it.
    ws.undoState = { revision: 0, undo: foreign("Edit"), redo: null, undo_len: 1, redo_len: 0 };
    mountTest(ViewHost, { target: document.body, props: { ws, children: html("<main></main>") } });
    flushSync();
    const shown = dialog('<span><button type="button" class="btn">Cancel</button></span>');
    flushSync();
    document.activeElement!.dispatchEvent(new KeyboardEvent("keydown", { key: "z", code: "KeyZ", ctrlKey: true, bubbles: true }));
    expect(keys).not.toHaveBeenCalled();
    await unmountTest(shown);
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "z", code: "KeyZ", ctrlKey: true }));
    await vi.waitFor(() => expect(keys).toHaveBeenCalledOnce());
  });
});
