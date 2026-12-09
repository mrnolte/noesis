// Multiple selection in the views.

import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { flushSync } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import type { TransactionDto } from "../api/bindings";
import { mfgView } from "../fixtures";
import { clearAnswers } from "../popup/answers";
import { Workspace } from "../shell/workspace.svelte";
import ViewTab from "./ViewTab.svelte";
import { cleanUp, mountTest, until } from "../../test/helpers";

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
async function mountMfg(): Promise<TransactionDto[]> {
  const view = mfgView();
  const executed: TransactionDto[] = [];
  mockIPC(
    (cmd, args) => {
      switch (cmd) {
        case "view_ontology":
          return view;
        case "execute":
          executed.push((args as { tx: TransactionDto }).tx);
          return { revision: view.revision + 1, label: "", effect: true, created: [] };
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
  await until(() => rowCells().length >= 2);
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
    expect(labels.some((l) => l.startsWith("Move Selected 2 Axioms to Ontology…"))).toBe(true);
    [...document.querySelectorAll<HTMLButtonElement>(".menu-pop .mi")].find((b) => b.textContent?.startsWith("Delete Selected 2 Axioms"))?.click();
    await until(() => executed.length === 1);
    expect(executed[0].label).toBe("Delete 2 Rows");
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
    [...document.querySelectorAll<HTMLButtonElement>(".menu-pop .mi")].find((b) => b.textContent?.startsWith("Move Selected 2 Axioms"))?.click();
    flushSync();
    expect(ws?.dialog.find("moveAxioms")?.value.ids.length).toBe(2);
  });
});
