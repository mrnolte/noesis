import { mockIPC } from "@tauri-apps/api/mocks";
import { flushSync } from "svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { cleanUp } from "../test/helpers";
import type { EntityName } from "./api/bindings";
import { Refused } from "./api/core";
import { msg, withIris, worded } from "./i18n/i18n.svelte";
import { endNames, EntityNames, HELD, labelsOf, nameOf, nameOr, shortOf, showNames, withNames } from "./names.svelte";

const [CELL, STATE] = ["http://e/#A", "http://e/#State"];
const named = (text: string, shared: string | null = null): EntityName => ({ text, short: text, shared, own: true });

/** The questions the core got; each waits for its answer. */
let asked: { iris: string[]; answer: (names: Record<string, EntityName>, settled?: boolean) => Promise<void>; refuse: () => Promise<void> }[];
let names: EntityNames;

const turn = () => new Promise((resolve) => setTimeout(resolve, 0));

beforeEach(() => {
  asked = [];
  mockIPC((command, args) => {
    if (command !== "entity_names") return null;
    const { iris } = args as { iris: string[] };
    return new Promise((resolve, reject) => {
      asked.push({
        iris,
        answer: (known, settled = true) => {
          resolve({ revision: 1, settled, names: iris.map((iri) => known[iri] ?? { text: `<${iri}>`, short: `<${iri}>`, shared: null, own: false }) });
          return turn() as Promise<void>;
        },
        refuse: () => {
          reject(new Error("gone"));
          return turn() as Promise<void>;
        },
      });
    });
  });
  names = new EntityNames();
  showNames(names);
});

afterEach(() => cleanUp({ afterUnmount: () => endNames(names) }));

/** Everything `read` gives, from now on until `stop`. */
function following<T>(read: () => T): { seen: T[]; stop: () => void } {
  const seen: T[] = [];
  const stop = $effect.root(() => {
    $effect(() => void seen.push(read()));
  });
  flushSync();
  return { seen, stop };
}

it("what_reads_a_name_follows_it_and_many_ask_once", async () => {
  const { seen, stop } = following(() => `${nameOr(CELL, ":A")} ${nameOr(STATE, ":State")}`);
  expect(seen).toEqual([":A :State"]);
  await turn();
  expect(asked.map((one) => one.iris)).toEqual([[CELL, STATE]]);
  await asked[0].answer({ [CELL]: named("cell") });
  expect(seen).toEqual([":A :State", "cell :State"]);
  names.changed(["http://e/#other", CELL]);
  expect(asked[1].iris, "only what is held").toEqual([CELL]);
  await asked[1].answer({ [CELL]: named("Zelle") });
  expect(seen.at(-1)).toBe("Zelle :State");
  stop();
});

it("another_short_form_of_the_same_name_is_told", async () => {
  const { seen, stop } = following(() => shortOf(CELL));
  await turn();
  await asked[0].answer({ [CELL]: { ...named("cell"), short: "a:A" } });
  names.changed([CELL]);
  await asked[1].answer({ [CELL]: { ...named("cell"), short: "b:A" } });
  expect(seen).toEqual([null, "a:A", "b:A"]);
  stop();
});

it("names_loaded_first_show_at_once", async () => {
  const loaded = names.load([CELL, CELL, STATE]);
  const again = names.load([STATE]);
  expect(asked.map((one) => one.iris)).toEqual([[CELL, STATE]]);
  await asked[0].answer({ [CELL]: named("cell") });
  await Promise.all([loaded, again]);
  const { seen, stop } = following(() => nameOr(CELL, ":A"));
  await turn();
  expect(seen).toEqual(["cell"]);
  await names.load([CELL, STATE]);
  expect(asked.length).toBe(1);
  stop();
});

it("a_name_told_apart_stays_until_the_core_knows_better", async () => {
  const loaded = names.load([STATE]);
  await asked[0].answer({ [STATE]: named("State") }, false);
  await loaded;
  names.renew();
  await asked[1].answer({ [STATE]: named("soma:State (State)", "State") });
  const { seen, stop } = following(() => nameOr(STATE, ":State"));
  // An axiom with it changed, and the core has not looked at all names again yet.
  names.changed([STATE]);
  await asked[2].answer({ [STATE]: named("State") }, false);
  expect(seen).toEqual(["soma:State (State)"]);
  names.changed([STATE]);
  await asked[3].answer({ [STATE]: named("Condition") }, false);
  expect(seen).toEqual(["soma:State (State)", "Condition"]);
  stop();
});

it("a_name_on_its_way_is_asked_again_when_names_change", async () => {
  const loaded = names.load([STATE]);
  names.renew();
  expect(asked.map((one) => one.iris)).toEqual([[STATE], [STATE]]);
  await asked[1].answer({ [STATE]: named("dul:State", "State") });
  await asked[0].answer({ [STATE]: named("State") }, false);
  await loaded;
  expect(names.of(STATE)?.text).toBe("dul:State");
});

it("an_answer_after_the_project_ended_names_nothing", async () => {
  const loaded = names.load([CELL]);
  const next = new EntityNames();
  showNames(next);
  endNames(names);
  await asked[0].answer({ [CELL]: named("old") });
  await loaded;
  expect(names.of(CELL)).toBeNull();
  expect(nameOr(CELL, ":A")).toBe(":A");
  await turn();
  expect(asked.length, "the next project asks for itself").toBe(2);
  names.changed([CELL]);
  names.renew();
  await names.load([STATE]);
  expect(asked.length).toBe(2);
  endNames(next);
});

it("without_an_answer_the_short_form_stays_and_is_asked_for_again", async () => {
  const loaded = names.load([CELL]);
  await asked[0].refuse();
  await loaded;
  expect(nameOr(CELL, ":A")).toBe(":A");
  await turn();
  expect(asked.length).toBe(2);
});

it("the_names_read_longest_ago_make_room", async () => {
  const many = Array.from({ length: HELD }, (_, i) => `http://e/#n${i}`);
  const loading = names.load([CELL, STATE, ...many.slice(2)]);
  await Promise.all(asked.map((one) => one.answer({})));
  await loading;
  names.of(CELL);
  const more = names.load(["http://e/#more"]);
  await asked.at(-1)?.answer({});
  await more;
  const before = asked.length;
  await names.load([CELL]);
  expect(asked.length).toBe(before);
  void names.load([STATE]);
  expect(asked.length).toBe(before + 1);
});

it("a_message_shows_names_but_an_error_and_what_is_copied_have_iris", async () => {
  const message = msg("undo-delete", { name: { type: "Entity", value: CELL } });
  expect(worded(message)).toContain(`<${CELL}>`);
  const loaded = names.load([CELL]);
  await asked[0].answer({ [CELL]: named("Geheim") });
  await loaded;
  expect(worded(message)).toContain("Geheim");
  expect(withIris(message)).toContain(`<${CELL}>`);
  expect(new Refused(message).message).not.toContain("Geheim");
});

it("a_change_of_what_nobody_shows_has_the_core_look_at_its_names", async () => {
  names.changed(["http://e/#other"]);
  expect(asked, "nothing shows a name").toEqual([]);
  const loaded = names.load([CELL]);
  await asked[0].answer({ [CELL]: named("cell") });
  await loaded;
  names.changed(["http://e/#other"]);
  expect(asked.map((one) => one.iris)).toEqual([[CELL], []]);
  await asked[1].answer({});
  names.changed([CELL, "http://e/#other"]);
  expect(asked[2].iris, "one question does for both").toEqual([CELL]);
  expect(asked.length).toBe(3);
});

it("a_label_that_begins_like_an_iri_names_its_entity", async () => {
  const loaded = names.load([CELL, STATE]);
  await asked[0].answer({ [CELL]: named("<5 µm particle") });
  await loaded;
  expect(nameOf(CELL)).toBe("<5 µm particle");
  expect(nameOf(STATE), "without a name of its own").toBe("State");
});

const deleting = (iri: string) => msg("undo-delete", { name: { type: "Entity", value: iri } });

it("a_menu_shows_the_beginning_of_a_label_as_long_as_a_paragraph_and_all_of_it_as_its_tip", async () => {
  const loaded = names.load([CELL, STATE]);
  const label = `The smallest unit of life that can live on its own,\n\n${"and more of it ".repeat(20)}`;
  await asked[0].answer({ [CELL]: named(label), [STATE]: named("x".repeat(70)) });
  await loaded;
  const whole = `Delete ${label.replace(/\s+/g, " ").trim()}`;
  expect(labelsOf([deleting(CELL), deleting(STATE), msg("action-copy")])).toEqual([
    { label: "Delete The smallest unit of life that can live on its own, and more…", title: whole },
    { label: `Delete ${"x".repeat(60)}…`, title: `Delete ${"x".repeat(70)}` },
    { label: "Copy", title: undefined },
  ]);
  expect(worded(deleting(CELL)), "elsewhere it is whole").toBe(whole);
  expect(nameOf(CELL)).toBe(label);
});

it("an_iri_keeps_its_end_where_it_is_cut", async () => {
  const long = (version: string) => `https://ontologies.example.org/manufacturing/machines-and-tools/releases/${version}`;
  const [old, next] = [long("2026-11-30"), long("2026-12-31")];
  const loaded = names.load([old, next]);
  // One is named by its IRI because the settings say so, the other for want of a name.
  await asked[0].answer({ [old]: named(old) });
  await loaded;
  const labels = labelsOf([deleting(old), deleting(next)]);
  expect(labels[0].label).toMatch(/^Delete https:.*….*2026-11-30$/);
  expect(labels[1].label).toMatch(/^Delete <?https:.*….*2026-12-31>?$/);
  expect(labels.map(({ title }) => title)).toEqual([worded(deleting(old)), worded(deleting(next))]);
  expect(worded(deleting(next))).toContain(next);
});

it("entries_of_one_menu_that_would_read_alike_show_their_names_whole", async () => {
  const same = "a".repeat(60).replace(/a{10}/g, "aaaaaaaaa ");
  const loaded = names.load([CELL, STATE]);
  await asked[0].answer({ [CELL]: named(`${same}and one`), [STATE]: named(`${same}and another`) });
  await loaded;
  expect(labelsOf([deleting(CELL), deleting(STATE)])).toEqual([
    { label: `Delete ${same}and one`, title: undefined },
    { label: `Delete ${same}and another`, title: undefined },
  ]);
  expect(labelsOf([deleting(CELL)])[0].label).toMatch(/…$/);
});

it("what_shows_names_from_the_start_does_not_wait_long_for_them", async () => {
  vi.useFakeTimers();
  try {
    let shown = false;
    void withNames(Promise.resolve([CELL]), (iris) => iris).then(() => (shown = true));
    await vi.advanceTimersByTimeAsync(999);
    expect(shown).toBe(false);
    await vi.advanceTimersByTimeAsync(1);
    expect(shown).toBe(true);
  } finally {
    vi.useRealTimers();
  }
});
