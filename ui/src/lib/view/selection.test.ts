// Multiple selection in the views.

import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { flushSync } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import { applyFirstFix, quickFixes } from "../actions/edit";
import type { TransactionDto } from "../api/bindings";
import { mfgView } from "../fixtures";
import { clearAnswers } from "../popup/answers";
import { Workspace } from "../shell/workspace.svelte";
import ViewTab from "./ViewTab.svelte";
import { cleanUp, mountTest, stubClipboard, until } from "../../test/helpers";
import { foreign, msg, worded } from "../i18n/i18n.svelte";

let ws: Workspace | null = null;

afterEach(() =>
  cleanUp({
    afterUnmount: () => {
      ws?.stop();
      ws = null;
      clearAnswers();
    },
  }),
);

/** Mounts the ontology tab of mfg; returns the transactions executed. */
async function mountMfg(axioms = 1): Promise<TransactionDto[]> {
  const view = mfgView();
  const [axiom] = view.general_class_axioms;
  view.general_class_axioms = Array.from({ length: axioms }, (_, i) => ({ ...axiom, id: { ...axiom.id, key: axiom.id.key + i } }));
  view.general_class_axiom_ids = view.general_class_axioms.map(({ id }) => id);
  const executed: TransactionDto[] = [];
  mockIPC(
    (cmd, args) => {
      switch (cmd) {
        case "view_ontology":
          return view;
        case "execute":
          executed.push((args as { tx: TransactionDto }).tx);
          return { revision: view.revision + 1, label: foreign(""), effect: true, created: [], renamed: [] };
        case "undo_state":
          return { revision: view.revision, undo: null, redo: null, undo_len: 0, redo_len: 0 };
        default:
          return null;
      }
    },
    { shouldMockEvents: true },
  );
  mockWindows("main");
  const w = new Workspace();
  ws = w;
  w.listen();
  w.project = { revision: 4, root: "/p", documents: [], current: 3, name: "p", has_settings: true };
  w.current = 3;
  w.documents.set(3, { id: 3, name: "mfg", editable: true } as never);
  w.openTab({ type: "ontology", doc: 3 });
  const tab = w.tab(w.active);
  if (!tab) throw new Error("no tab");
  mountTest(ViewTab, { target: document.body, props: { ws: w, tab } });
  await until(() => rowCells().length >= axioms + 1);
  return executed;
}

/** The cells of rows of axioms. */
function rowCells(): HTMLElement[] {
  return [...document.querySelectorAll<HTMLElement>('.cell[data-key^="r:"]')].filter((c) => c.querySelector(".row") !== null);
}

function press(cell: Element, init: MouseEventInit) {
  cell.querySelector(".row")?.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true, ...init }));
  flushSync();
}

describe("multiple selection in views", () => {
  it("selects_and_deletes_prefixes_in_one_transaction", async () => {
    const executed = await mountMfg();
    await until(() => document.querySelectorAll('.tr[data-table="prefixes"]:not(.th)').length === 2);
    const prefixes = [...document.querySelectorAll<HTMLElement>('.tr[data-table="prefixes"]:not(.th)')];
    prefixes.forEach((row) => row.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true, ctrlKey: true })));
    flushSync();
    expect(document.querySelectorAll(".cell.selected").length).toBe(2);
    prefixes[1].dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
    flushSync();
    const button = [...document.querySelectorAll<HTMLButtonElement>(".menu-pop .mi")].find((b) => b.textContent?.startsWith("Delete Selected 2 Prefixes"));
    expect(button).toBeDefined();
    button?.click();
    await until(() => executed.length === 1);
    expect(executed[0].commands).toEqual([{ type: "RemovePrefix", doc: 3, prefix: "" }, { type: "RemovePrefix", doc: 3, prefix: "bfo" }]);
  });
  it("ctrl_and_shift_click_select_rows_and_delete_them_as_one_step", async () => {
    const executed = await mountMfg();
    const cells = rowCells();
    press(cells[0], { ctrlKey: true });
    press(cells[1], { ctrlKey: true });
    expect(document.querySelectorAll(".cell.selected").length).toBe(2);
    // The menu of a selected row acts on all of them.
    cells[1].querySelector(".row")?.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 10, clientY: 10 }));
    flushSync();
    const labels = [...document.querySelectorAll(".menu-pop .mi")].map((b) => b.textContent?.trim() ?? "");
    expect(labels.some((l) => l.startsWith("Delete Selected 2 Axioms"))).toBe(true);
    expect(labels.some((l) => l.startsWith("Move 2 Axioms to Ontology…"))).toBe(true);
    [...document.querySelectorAll<HTMLButtonElement>(".menu-pop .mi")].find((b) => b.textContent?.startsWith("Delete Selected 2 Axioms"))?.click();
    await until(() => executed.length === 1);
    expect(worded(executed[0].label)).toBe("Delete 2 Rows");
    expect(executed[0].commands.map((c) => c.type)).toEqual(["RemoveComponent", "RemoveComponent"]);
  });

  it("plain_click_selects_one_and_shift_click_a_range", async () => {
    await mountMfg();
    const cells = rowCells();
    press(cells[0], {});
    press(cells[1], { shiftKey: true });
    expect(document.querySelectorAll(".cell.selected").length).toBe(2);
    // A plain click on a row leaves it alone selected (no highlight for one).
    press(cells[1], {});
    expect(document.querySelectorAll(".cell.selected").length).toBe(0);
  });

  it("move_request_from_the_menu", async () => {
    await mountMfg();
    const cells = rowCells();
    press(cells[0], { ctrlKey: true });
    press(cells[1], { ctrlKey: true });
    cells[0].querySelector(".row")?.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 10, clientY: 10 }));
    flushSync();
    [...document.querySelectorAll<HTMLButtonElement>(".menu-pop .mi")].find((b) => b.textContent?.startsWith("Move 2 Axioms"))?.click();
    flushSync();
    expect(ws?.dialog.find("moveAxioms")?.value.ids.length).toBe(2);
  });
});

describe("keys of the rows", () => {
  /** Presses a key at the row of `cell`, as the view gets it. */
  function key(cell: Element, init: KeyboardEventInit): KeyboardEvent {
    const event = new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init });
    cell.querySelector(".row")?.dispatchEvent(event);
    flushSync();
    return event;
  }

  it("delete_removes_the_selected_rows_as_one_step", async () => {
    const executed = await mountMfg();
    const [first, second] = rowCells();
    // Two selected rows go as one step.
    press(first, { ctrlKey: true });
    press(second, { ctrlKey: true });
    expect(key(second, { key: "Delete" }).defaultPrevented).toBe(true);
    await until(() => executed.length === 1);
    expect(executed[0].commands).toHaveLength(2);
  });

  it("a_key_on_a_row_outside_the_selection_leaves_the_selection", async () => {
    await mountMfg();
    const cells = rowCells();
    const prefixes = [...document.querySelectorAll<HTMLElement>('.tr[data-table="prefixes"]:not(.th)')];
    prefixes.forEach((row) => row.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true, ctrlKey: true })));
    flushSync();
    expect(document.querySelectorAll(".cell.selected").length).toBe(2);
    // Alt+↓ on a row of axioms acts on that row only, and the prefixes stay selected.
    key(cells[0], { key: "ArrowDown", altKey: true });
    expect(document.querySelectorAll(".cell.selected").length).toBe(2);
  });

  /** What Move Axioms takes, as keys of the cells. */
  const moved = (): string[] => {
    const ids = ws?.movable.get(ws.active ?? "")?.() ?? [];
    return rowCells().filter((cell) => ids.some((id) => cell.dataset.key?.endsWith(`:${id.key}`))).map((cell) => cell.dataset.key ?? "");
  };
  const marked = (): string[] => [...document.querySelectorAll<HTMLElement>(".cell.selected")].map((cell) => cell.dataset.key ?? "");

  it("a_row_taken_out_of_the_selection_is_not_what_actions_take", async () => {
    const executed = await mountMfg(2);
    const copied = stubClipboard();
    const [first, second, third] = rowCells();
    for (const cell of [first, second, third]) press(cell, { ctrlKey: true });
    press(third, { ctrlKey: true });
    expect(marked()).toEqual([first.dataset.key, second.dataset.key]);
    expect(moved()).toEqual(marked());
    key(third, { key: "c", code: "KeyC", ctrlKey: true });
    await until(() => copied.length === 1);
    expect(copied[0].split("\n")).toHaveLength(2);
    // The menu the keyboard opens, too.
    key(third, { key: "F10", shiftKey: true });
    expect([...document.querySelectorAll(".menu-pop .mi")].some((b) => b.textContent?.trim().startsWith("Delete Selected 2 Axioms"))).toBe(true);
    // Down to one: it shows, as the focus is elsewhere.
    press(second, { ctrlKey: true });
    expect(marked()).toEqual([first.dataset.key]);
    expect(moved()).toEqual(marked());
    key(second, { key: "Delete" });
    await until(() => executed.length === 1);
    expect(executed[0].commands).toHaveLength(1);
  });

  it("all_rows_selected_from_a_title_are_what_actions_take", async () => {
    await mountMfg();
    const title = [...document.querySelectorAll<HTMLElement>(".cell[data-focus]")].find((cell) => cell.querySelector(".sec-h"));
    if (!title) throw new Error("no title");
    title.focus();
    title.dispatchEvent(new KeyboardEvent("keydown", { key: "a", code: "KeyA", ctrlKey: true, bubbles: true, cancelable: true }));
    flushSync();
    expect(marked().length).toBeGreaterThan(1);
    expect(moved()).toEqual(marked());
  });

  it("the_focus_leaving_the_selection_ends_it", async () => {
    await mountMfg(2);
    const [first, second, third] = rowCells();
    press(first, {});
    // Tab leads on to another row.
    third.focus();
    flushSync();
    expect(marked()).toEqual([]);
    expect(moved()).toEqual([third.dataset.key]);
    // Within the selection it stays.
    press(first, {});
    press(second, { shiftKey: true });
    first.focus();
    flushSync();
    expect(marked()).toEqual([first.dataset.key, second.dataset.key]);
    third.focus();
    flushSync();
    expect(marked()).toEqual([]);
    expect(moved()).toEqual([third.dataset.key]);
  });

  it("a_press_with_ctrl_adds_the_row_though_it_takes_the_focus_first", async () => {
    await mountMfg();
    const [first, second] = rowCells();
    press(first, {});
    second.querySelector(".row")?.dispatchEvent(new MouseEvent("pointerdown", { bubbles: true, ctrlKey: true }));
    second.focus();
    press(second, { ctrlKey: true });
    window.dispatchEvent(new MouseEvent("pointerup"));
    expect(marked()).toEqual([first.dataset.key, second.dataset.key]);
  });

  it("delete_removes_the_row_in_focus", async () => {
    const executed = await mountMfg();
    const [first] = rowCells();
    press(first, {});
    expect(key(first, { key: "Delete" }).defaultPrevented).toBe(true);
    await until(() => executed.length === 1);
    expect(executed[0].commands).toHaveLength(1);
  });

  it("ctrl_c_copies_the_row_or_the_selection_unless_text_is_selected", async () => {
    await mountMfg();
    const copied = stubClipboard();
    const [first, second] = rowCells();
    press(first, {});
    window.getSelection()?.removeAllRanges();
    expect(key(first, { key: "c", code: "KeyC", ctrlKey: true }).defaultPrevented).toBe(true);
    await until(() => copied.length === 1);
    expect(copied[0].split("\n")).toHaveLength(1);
    // Both selected rows, one per line.
    press(second, { ctrlKey: true });
    window.getSelection()?.removeAllRanges();
    key(second, { key: "c", code: "KeyC", ctrlKey: true });
    await until(() => copied.length === 2);
    expect(copied[1].split("\n")).toHaveLength(2);
    // Text selected with the pointer: the browser copies that.
    const range = document.createRange();
    range.selectNodeContents(first.querySelector(".row") as Node);
    window.getSelection()?.removeAllRanges();
    window.getSelection()?.addRange(range);
    expect(key(first, { key: "c", code: "KeyC", ctrlKey: true }).defaultPrevented).toBe(false);
    window.getSelection()?.removeAllRanges();
  });

  it("quick_fixes_are_on_only_where_the_item_in_focus_has_problems", async () => {
    await mountMfg();
    // An item that is no row of axioms: the declarations or a section title carry problems too.
    const other = [...document.querySelectorAll<HTMLElement>(".cell[data-focus]")].find((c) => !c.dataset.focus?.startsWith("r:"));
    if (!other) throw new Error("no item other than rows");
    other.focus();
    flushSync();
    expect(quickFixes.enabled?.(null)).toEqual(msg("problems-none-here"));
    expect(applyFirstFix.enabled?.(null)).toEqual(msg("problems-none-here"));
    // A mark of a problem in it, as the view draws one (the mocked core reports no problems).
    const mark = document.createElement("span");
    mark.dataset.problems = "d1";
    other.append(mark);
    expect(quickFixes.enabled?.(null)).toBe(true);
    expect(applyFirstFix.enabled?.(null)).toBe(true);
  });

  it("a_key_in_a_field_belongs_to_the_field", async () => {
    const executed = await mountMfg();
    const [first] = rowCells();
    press(first, {});
    const field = first.appendChild(document.createElement("input"));
    const event = new KeyboardEvent("keydown", { key: "Delete", bubbles: true, cancelable: true });
    field.dispatchEvent(event);
    expect(event.defaultPrevented).toBe(false);
    expect(executed).toEqual([]);
  });
});
