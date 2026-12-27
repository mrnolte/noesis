// Which annotation is which through own changes: a row keeps its key by it, and no two of an axiom share one.

import { mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, expect, it } from "vitest";
import type { AppliedDto, FieldEditDto } from "../api/bindings";
import { cleanUp } from "../../test/helpers";
import { foreign } from "../i18n/i18n.svelte";
import { FieldEdit, FieldEdits } from "./fieldedits.svelte";

afterEach(() => cleanUp());

const AXIOM = "3:86";
const answer = (revision: number, ...names: [before: string, after: string][]): AppliedDto => ({
  revision,
  label: null,
  effect: true,
  changed_docs: [3],
  created: [],
  renamed: names.map(([before, after]) => ({ axiom: { doc: 3, key: 86 }, before, after })),
});
const edit = (edits: FieldEdits, revision: number, ...names: [string, string][]) => edits.inTurn(`axiom:${AXIOM}`, async () => answer(revision, ...names));

it("an_annotation_stays_the_same_through_own_changes_and_steps_back_and_forth", async () => {
  const edits = new FieldEdits(() => true);
  const at = (revision: number, ...marks: string[]) => marks.map((mark) => edits.identity(AXIOM, mark, revision));
  await edit(edits, 5, ["alpha", "zeta"], ["inner", "inner of zeta"]);
  expect(at(4, "alpha", "beta", "inner")).toEqual(["alpha", "beta", "inner"]);
  expect(at(5, "zeta", "beta", "inner of zeta")).toEqual(["alpha", "beta", "inner"]);
  await edits.step(Promise.resolve(answer(6, ["zeta", "alpha"], ["inner of zeta", "inner"])));
  expect(at(6, "alpha", "inner")).toEqual(["alpha", "inner"]);
  await edits.step(Promise.resolve(answer(7, ["alpha", "zeta"], ["inner", "inner of zeta"])));
  expect(at(7, "zeta")).toEqual(["alpha"]);
  // Of another axiom nothing changed.
  expect(edits.identity("3:87", "zeta", 7)).toBe("zeta");
  expect(edits.markOf(AXIOM, "alpha")).toBe("zeta");
});

it("an_annotation_that_takes_the_words_another_had_is_not_that_one", async () => {
  const edits = new FieldEdits(() => true);
  await edit(edits, 5, ["alpha", "zeta"]);
  // Added after: it says what the other said before.
  const added = edits.identity(AXIOM, "alpha", 6);
  expect(added).not.toBe(edits.identity(AXIOM, "zeta", 6));
  await edit(edits, 7, ["alpha", "omega"]);
  expect(edits.identity(AXIOM, "omega", 7)).toBe(added);
  expect([edits.markOf(AXIOM, "alpha"), edits.markOf(AXIOM, added)]).toEqual(["zeta", "omega"]);
  // The second becomes what the first was in turn.
  await edit(edits, 8, ["zeta", "psi"]);
  await edit(edits, 9, ["omega", "zeta"]);
  expect([edits.identity(AXIOM, "psi", 9), edits.identity(AXIOM, "zeta", 9)]).toEqual(["alpha", added]);
});

it("answers_that_come_in_another_order_name_the_same", async () => {
  const edits = new FieldEdits(() => true);
  await edits.step(Promise.resolve(answer(6, ["zeta", "psi"])));
  await edits.step(Promise.resolve(answer(5, ["alpha", "zeta"])));
  expect(edits.identity(AXIOM, "psi", 6)).toBe("alpha");
  expect(edits.markOf(AXIOM, "alpha")).toBe("psi");
});

it("a_change_is_awaited_until_it_is_answered_or_refused", async () => {
  const edits = new FieldEdits(() => true);
  let refuse!: () => void;
  const step = edits.step(new Promise((_, no) => (refuse = () => no(new Error("refused")))));
  expect(edits.awaits(AXIOM)).toBe(true);
  const over = edits.answered([AXIOM]);
  refuse();
  await expect(step).rejects.toThrow("refused");
  await over;
  expect(edits.awaits(AXIOM)).toBe(false);
});

it("a_step_reads_each_name_it_brings_a_fixed_number_of_times", async () => {
  const readsOf = async (axioms: number) => {
    let reads = 0;
    const renamed = Array.from({ length: axioms }, (_, key) => ({
      get axiom() {
        reads++;
        return { doc: 3, key };
      },
      before: `a${key}`,
      after: `b${key}`,
    }));
    const edits = new FieldEdits(() => true);
    await edits.step(Promise.resolve({ ...answer(5), renamed }));
    expect(edits.markOf(`3:${axioms - 1}`, `a${axioms - 1}`)).toBe(`b${axioms - 1}`);
    return reads / axioms;
  };
  expect(await readsOf(400)).toBe(await readsOf(4));
});

it.each(["AddToEntity", "AddToOntology"] as const)("a_text_typed_on_in_a_new_row_does_not_pass_over_a_change_from_disk: %s", async (type) => {
  const sent: FieldEditDto[] = [];
  let revision = 4;
  mockIPC((cmd, args) => {
    if (cmd !== "edit_field") return null;
    sent.push((args as { edit: FieldEditDto }).edit);
    return { revision: 4 + sent.length, label: foreign(""), effect: true, changed_docs: [3], created: sent.length === 1 ? [{ doc: 3, key: 500 }] : [], renamed: [] };
  });
  const view = { live: true, revision: () => revision, here: () => true, settled: async () => {} };
  const target = type === "AddToEntity" ? { type, doc: 3, iri: "http://e/A", group: "class.subClassOf" } : { type, doc: 3, group: "GeneralClassAxioms" as const };
  const edit = new FieldEdit(new FieldEdits(() => true), target, view);
  expect(await edit.send({ type: "Text", text: "one" })).toBeNull();
  // The new axiom changed on disk and the view shows that; the field still holds what was typed.
  revision = 9;
  expect(await edit.send({ type: "Text", text: "one more" })).toBeNull();
  // The core finds the conflict by the revision of before.
  expect(sent.map((one) => [one.target.type, one.expected])).toEqual([[type, 4], ["Row", 5]]);
});
