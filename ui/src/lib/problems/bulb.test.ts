import { mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, expect, it } from "vitest";
import type { Diagnostic, Severity } from "../api/bindings";
import { foreign } from "../i18n/i18n.svelte";
import { cleanUp, until } from "../../test/helpers";
import { type Bulb, BulbLookup, bulbOf } from "./bulb";

let lookup: BulbLookup | null = null;
afterEach(() => cleanUp({ afterUnmount: () => lookup?.end() }));

const problem = (id: string, severity: Severity, fixes = 1): Diagnostic => ({
  id,
  rule: "r",
  severity,
  locations: [],
  message: foreign(id),
  detail: null,
  related: [],
  fixes: Array.from({ length: fixes }, (_, i) => ({ title: foreign(`Fix ${i}`), kind: { type: "Change", components: 1 }, key: `k${i}`, name: `k${i}` })),
  suppressible: true,
});

it("a_fix_of_any_severity_shows_the_bulb_and_an_error_makes_it_red", () => {
  expect(bulbOf([problem("a", "Info")])).toEqual({ ids: ["a"], error: false });
  expect(bulbOf([problem("a", "Warning"), problem("b", "Error")])).toEqual({ ids: ["a", "b"], error: true });
  // The error has no fix: the bulb stands for the warning.
  expect(bulbOf([problem("a", "Warning"), problem("b", "Error", 0)])).toMatchObject({ error: false });
  expect(bulbOf([problem("a", "Error", 0)])).toBeNull();
  expect(bulbOf([])).toBeNull();
});

it("a_late_answer_shows_no_bulb_for_the_row_before", async () => {
  const answers = new Map<string, (found: Diagnostic[]) => void>();
  mockIPC((cmd, args) => (cmd === "diagnostics_by_id" ? new Promise((resolve) => answers.set((args as { ids: string[] }).ids[0], resolve)) : null));
  const shown: (Bulb | null)[] = [];
  lookup = new BulbLookup((bulb) => shown.push(bulb));
  lookup.look(() => ["old"]);
  await until(() => answers.has("old"));
  lookup.look(() => ["new"]);
  answers.get("old")!([problem("old", "Error")]);
  await until(() => answers.has("new"));
  answers.get("new")!([problem("new", "Warning")]);
  await until(() => shown.length > 0);
  expect(shown).toEqual([{ ids: ["new"], error: false }]);
  // Its owner ended: nothing is shown any more.
  lookup.look(() => ["late"]);
  await until(() => answers.has("late"));
  lookup.end();
  answers.get("late")!([problem("late", "Warning")]);
  await new Promise((resolve) => setTimeout(resolve, 10));
  expect(shown).toHaveLength(1);
});

it("a_failing_lookup_shows_no_bulb", async () => {
  mockIPC(() => {
    throw new Error("no answer");
  });
  const shown: (Bulb | null)[] = [];
  lookup = new BulbLookup((bulb) => shown.push(bulb));
  lookup.look(() => ["a"]);
  await until(() => shown.length > 0);
  expect(shown).toEqual([null]);
});
