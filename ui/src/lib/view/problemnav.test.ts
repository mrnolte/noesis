import { flushSync } from "svelte";
import { afterEach, expect, it } from "vitest";
import type { ViewProblem } from "../api/bindings";
import { mfgView } from "../fixtures";
import { Workspace } from "../shell/workspace.svelte";
import { cleanUp } from "../../test/helpers";
import { arrangeOntology } from "./model";
import { ProblemNav } from "./problemnav.svelte";
import { ViewState } from "./state.svelte";

let state: ViewState | null = null;
let ws: Workspace | null = null;
afterEach(() => cleanUp({ afterUnmount: () => {
  state?.dispose();
  ws?.stop();
} }));

const POPUPS = { revision: () => 0, tagClass: () => "", showAt: () => undefined, pin: () => undefined };

it("a_jump_finds_its_row_again_as_the_rows_move_under_it", async () => {
  ws = new Workspace();
  ws.openTab({ type: "ontology", doc: 3 });
  const tab = ws.tab(ws.active)!;
  const s = (state = new ViewState(ws, () => tab));
  const view = mfgView();
  s.view = arrangeOntology(view);
  s.shown = tab.key;
  flushSync();
  const { id } = view.imports[0].row;
  const problem: ViewProblem = { id: "a", rule: "r", severity: "Error", value_type_path: null, counted: true, anchor: { type: "Row", axiom: id, iri: null, literal: null } };
  const scrolled: number[] = [];
  const focused: string[] = [];
  s.list = { element: () => document.body, offset: (i: number) => i, scrollTo: (y: number) => scrolled.push(y), scrollToIndex: () => {} } as never;
  const { focusAt } = s;
  let changed = false;
  (s as { focusAt: typeof focusAt }).focusAt = async (index) => {
    focused.push(s.items[index].key);
    if (changed) return;
    changed = true;
    // Another program added an import before it.
    const [first] = view.imports;
    s.view = arrangeOntology({ ...view, revision: 5, imports: [{ ...first, iri: "http://e/new", row: { ...first.row, id: { doc: 3, key: 999 } } }, ...view.imports] });
    flushSync();
  };
  await new ProblemNav(s, POPUPS).show(problem, null);
  const key = `i:${id.doc}:${id.key}`;
  expect(focused.every((at) => at === key)).toBe(true);
  expect(scrolled).toEqual([s.indexOf(key)]);
});
