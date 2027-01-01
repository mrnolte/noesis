import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { createRawSnippet, flushSync } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import type { Diagnostic, QuickFix, QuickFixPreview } from "../api/bindings";
import { changedSpans, pairs } from "./changedSpan";
import ChangeShown from "./ChangeShown.svelte";
import { foreign } from "../i18n/i18n.svelte";
import { Workspace } from "../shell/workspace.svelte";
import { problemMenu } from "../actions/problem";
import { applyFirstFixAt, FIX_GONE, switchRuleOff, problemIds, runFix, showFixesAt, showFixesOf } from "./quickfix";
import { ProjectSession } from "../shell/session.svelte";
import ViewHost from "../shell/ViewHost.svelte";
import { app } from "../actions/platform.svelte";
import { cleanUp, mountTest, noticeText, until } from "../../test/helpers";

it("the_changed_span_leaves_shared_text_and_whole_emoji_alone", () => {
  expect(changedSpans("name: 😀!", "name: 😃!")).toEqual([{ from: 6, to: 8 }]);
  expect(changedSpans("abc", "abXc")).toEqual([]);
  expect(changedSpans("abXc", "abc")).toEqual([{ from: 2, to: 3 }]);
  expect(changedSpans("abc", "abc")).toEqual([]);
  expect(changedSpans("", "abc")).toEqual([]);
});

it("every_changed_part_of_a_line_has_its_own_span", () => {
  const parts = (text: string, other: string) => changedSpans(text, other).map(({ from, to }) => text.slice(from, to));
  expect(parts("hasPart some Motor and hasColor only Red", "hasPart some Pump and hasColor only Blue")).toEqual(["Motor", "Red"]);
  // Words that changed side by side are one part, with the space between them.
  expect(parts("label one two three", "label four five three")).toEqual(["one two"]);
  // Too long to compare word by word: from the first change to the last.
  const long = (word: string) => Array.from({ length: 2000 }, (_, i) => `${word}${i}`).join(" ");
  expect(changedSpans(`x ${long("a")} y`, `x ${long("b")} y`)).toHaveLength(1);
});

it("lines_pair_with_the_one_they_became_not_with_the_one_at_their_place", () => {
  const row = (text: string, depth = 0) => ({ depth, tokens: text.split(" ").flatMap((word, i) => [...(i ? [{ type: "Space" as const, text: " " }] : []), { type: "Punct" as const, text: word }]) });
  const removed = [row("Machine comment Old"), row("Asset label Thing")];
  const added = [row("Prefix added first"), row("Machine comment New"), row("Asset label Object")];
  const lines = (...texts: string[]) => texts.map((text) => ({ text, depth: 0 }));
  expect(pairs(lines("A label B"), lines("C", "A label D", "A"))).toEqual([[0, 1]]);
  expect(pairs([{ text: "Machine comment Old", depth: 1 }], lines("Machine comment New"))).toEqual([]);
  mountTest(ChangeShown, { target: document.body, props: { preview: { key: "p", files: [], label: foreign("Fix"), removed, added, other: [], warnings: [], confirm: false } } });
  flushSync();
  expect([...document.querySelectorAll(".line")].map((line) => [...line.querySelectorAll("mark")].map((mark) => mark.textContent))).toEqual([["Old"], ["Thing"], [], ["New"], ["Object"]]);
});

let ws: Workspace | null = null;

afterEach(() =>
  cleanUp({
    afterUnmount: () => {
      ws?.stop();
      ws = null;
    },
  }),
);

const location = { file: "/p/a.ttl", line: 1, column: 1, range: null, doc: 3, axiom: null, anchor: null, view: null };

function diagnostic(fix: Omit<QuickFix, "key" | "name"> & { name?: string }, key = "k"): Diagnostic {
  return { id: "d1", rule: "r", severity: "Warning", locations: [location], message: foreign(""), detail: null, related: [], fixes: [{ name: fix.title.id, ...fix, key }], suppressible: true };
}

const preview = (over: Partial<QuickFixPreview> = {}): QuickFixPreview => ({ key: "p", files: [], label: foreign("Fix"), added: [], removed: [], other: [], warnings: [], confirm: false, ...over });
const changedError = { diagnostics: [], code: "PreviewChanged", message: foreign("changed"), rejection: null, field: null, unsaved: null, path: null };
const title = foreign;
const question = () => ws?.dialog.find("quickfixInput")?.value ?? ws?.dialog.find("quickfixPreview")?.value ?? null;

function setup(handler: (cmd: string, args: unknown) => unknown) {
  const calls: string[] = [];
  mockIPC(
    (cmd, args) => {
      calls.push(cmd);
      const answer = handler(cmd, args);
      return answer === undefined ? null : answer;
    },
    { shouldMockEvents: true },
  );
  mockWindows("main");
  ws = new Workspace();
  return calls;
}

describe("quick fixes", () => {
  it("single_axiom_fix_applies_directly", async () => {
    const calls = setup((cmd) => (cmd === "preview_quick_fix" ? preview() : undefined));
    const done = await runFix(ws!, diagnostic({ title: title("Remove Import"), kind: { type: "Change", components: 1 } }), 0);
    expect(done).toBe(true);
    expect(calls).toContain("apply_quick_fix");
    expect(question()).toBeNull();
  });

  it("confirm_opens_preview", async () => {
    const calls = setup((cmd) => (cmd === "preview_quick_fix" ? preview({ confirm: true }) : undefined));
    const running = runFix(ws!, diagnostic({ title: title("Remove Unused Prefixes"), kind: { type: "Change", components: 3 } }), 0);
    for (let i = 0; i < 50 && question() === null; i++) await new Promise((r) => setTimeout(r, 5));
    expect(question()?.type).toBe("preview");
    expect(calls).not.toContain("apply_quick_fix");
    ws!.dialog.find("quickfixPreview")?.value.resolve(null);
    expect(await running).toBe(false);
    expect(calls).not.toContain("apply_quick_fix");
  });

  it("input_fix_asks_first", async () => {
    const calls = setup((cmd) => (cmd === "preview_quick_fix" ? preview() : undefined));
    const running = runFix(ws!, diagnostic({ title: title("Map to Local File…"), kind: { type: "Input", input: "FilePath", initial: "", prompt: foreign("Local Ontology File") } }), 0);
    for (let i = 0; i < 50 && question() === null; i++) await new Promise((r) => setTimeout(r, 5));
    expect(question()?.type).toBe("input");
    expect(calls).not.toContain("preview_quick_fix");
    ws!.dialog.find("quickfixInput")?.value.resolve("/p/x.owl");
    expect(await running).toBe(true);
    expect(calls).toContain("apply_quick_fix");
  });

  it("a_refused_input_stays_in_the_dialog", async () => {
    const asked: unknown[] = [];
    const calls = setup((cmd, args) => {
      if (cmd !== "preview_quick_fix") return undefined;
      const { input } = args as { input: string };
      asked.push(input);
      if (input === "not an IRI") throw { ...changedError, code: "Invalid", message: foreign("Not an absolute IRI") };
      return preview();
    });
    const w = ws!;
    mountTest(ViewHost, { target: document.body, props: { ws: w, children: createRawSnippet(() => ({ render: () => "<main></main>" })) } });
    const running = runFix(w, diagnostic({ title: title("Set Version IRI…"), kind: { type: "Input", input: "Text", initial: "", prompt: foreign("Version IRI") } }), 0);
    await until(() => document.querySelector("#fix-input") !== null);
    const field = () => document.querySelector<HTMLInputElement>("#fix-input");
    const enter = (text: string) => {
      const input = field();
      if (!input) throw new Error("the dialog is gone");
      input.value = text;
      input.dispatchEvent(new Event("input", { bubbles: true }));
      flushSync();
      document.querySelector<HTMLButtonElement>("button.pri")?.click();
    };
    enter("not an IRI");
    await until(() => asked.length === 1);
    await until(() => document.querySelector('[role="alert"]') !== null);
    expect(field()?.value).toBe("not an IRI");
    expect(field()?.getAttribute("aria-invalid")).toBe("true");
    expect(document.querySelector('[role="alert"]')?.textContent).toBe("Not an absolute IRI");
    expect(w.error).toBe("");
    enter("http://e/2.0");
    expect(await running).toBe(true);
    expect(asked).toEqual(["not an IRI", "http://e/2.0"]);
    expect(calls.filter((c) => c === "apply_quick_fix")).toHaveLength(1);
    await until(() => field() === null);
  });

  it("a_second_question_answers_the_first_with_nothing_and_the_first_cannot_close_it", async () => {
    const calls = setup((cmd) => (cmd === "preview_quick_fix" ? preview() : undefined));
    const fix = diagnostic({ title: title("Add Comment…"), kind: { type: "Input", input: "Text", initial: "", prompt: foreign("Comment") } });
    const first = runFix(ws!, fix, 0);
    for (let i = 0; i < 50 && question() === null; i++) await new Promise((r) => setTimeout(r, 5));
    const asked = question();
    const second = runFix(ws!, fix, 0);
    for (let i = 0; i < 50 && question() === asked; i++) await new Promise((r) => setTimeout(r, 5));
    // The first gets no answer of the second: it ends without a fix.
    expect(await first).toBe(false);
    const shown = question();
    expect(shown).not.toBeNull();
    if (asked?.type === "input") asked.resolve("late");
    expect(question()).toBe(shown);
    if (shown?.type === "input") shown.resolve("text");
    expect(await second).toBe(true);
    expect(calls.filter((c) => c === "apply_quick_fix").length).toBe(1);
  });

  it("an_open_question_ends_with_its_project", async () => {
    setup(() => undefined);
    const fix = diagnostic({ title: title("Add Comment…"), kind: { type: "Input", input: "Text", initial: "", prompt: foreign("Comment") } });
    const running = runFix(ws!, fix, 0);
    for (let i = 0; i < 50 && question() === null; i++) await new Promise((r) => setTimeout(r, 5));
    expect(question()).not.toBeNull();
    ws!.session.end();
    expect(await running).toBe(false);
  });

  it("the_preview_of_a_fix_shows_what_it_warns_of", async () => {
    setup((cmd) => (cmd === "preview_quick_fix" ? preview({ confirm: true, warnings: [foreign("isPartOf exists already")] }) : undefined));
    const w = ws!;
    mountTest(ViewHost, { target: document.body, props: { ws: w, children: createRawSnippet(() => ({ render: () => "<main></main>" })) } });
    const running = runFix(w, diagnostic({ title: title("Create Inverse"), kind: { type: "Change", components: 0 } }), 0);
    await until(() => document.querySelector(".note.warn") !== null);
    expect(document.querySelector(".note.warn")?.textContent?.trim()).toBe("isPartOf exists already");
    w.dialog.find("quickfixPreview")?.value.resolve(null);
    expect(await running).toBe(false);
  });

  it("a_late_quickfix_preview_cannot_replace_an_action_opened_after_it", async () => {
    let answer!: (plan: QuickFixPreview) => void;
    setup((cmd) => cmd === "preview_quick_fix" ? new Promise((resolve) => (answer = resolve)) : undefined);
    const w = ws!;
    const running = runFix(w, diagnostic({ title: title("Remove Prefixes"), kind: { type: "Change", components: 3 } }), 0);
    await until(() => answer !== undefined);
    const rename = w.dialog.replace({ type: "renameProject" });
    answer(preview({ confirm: true }));
    await new Promise((resolve) => setTimeout(resolve, 10));
    expect(w.dialog.current).toBe(rename);
    expect(await running).toBe(false);
  });

  it("a_refused_apply_leaves_a_newer_dialog_open_and_is_reported", async () => {
    let rejectApply!: (error: unknown) => void;
    const fix = { title: title("Remove Prefixes"), kind: { type: "Change" as const, components: 3 } };
    const calls = setup((cmd) => {
      if (cmd === "preview_quick_fix") return preview({ confirm: true });
      if (cmd === "apply_quick_fix") return new Promise((_resolve, reject) => (rejectApply = reject));
      if (cmd === "diagnostics_by_id") return [diagnostic(fix, "k2")];
      return undefined;
    });
    const w = ws!;
    const running = runFix(w, diagnostic(fix), 0);
    await until(() => w.dialog.current?.type === "quickfixPreview");
    w.dialog.find("quickfixPreview")?.value.resolve(true);
    await until(() => rejectApply !== undefined);
    const rename = w.dialog.replace({ type: "renameProject" });
    rejectApply(changedError);
    expect(await running).toBe(false);
    expect(w.dialog.current).toBe(rename);
    expect(calls.filter((cmd) => cmd === "apply_quick_fix")).toHaveLength(1);
    expect(w.error).toBe("changed");
  });

  it("a_quick_fix_waiting_for_its_preview_cannot_apply_in_the_next_project", async () => {
    let answer!: (value: QuickFixPreview) => void;
    const calls = setup((cmd) => cmd === "preview_quick_fix" ? new Promise((resolve) => (answer = resolve)) : undefined);
    const w = ws!;
    const running = runFix(w, diagnostic({ title: title("Remove Import"), kind: { type: "Change", components: 1 } }), 0);
    await until(() => answer !== undefined);
    const old = w.session;
    w.session = new ProjectSession(w);
    old.end();
    answer(preview());
    expect(await running).toBe(false);
    expect(calls).not.toContain("apply_quick_fix");
  });

  it("navigate_opens_location", async () => {
    const calls = setup(() => undefined);
    const wanted = { ...location, view: { type: "Entity" as const, iri: "http://e/A" }, anchor: null };
    const done = await runFix(ws!, diagnostic({ title: title("Go to Import"), kind: { type: "Navigate", location: wanted } }), 0);
    expect(done).toBe(true);
    expect(calls).not.toContain("preview_quick_fix");
    expect(ws!.pendingReveal?.view).toEqual({ type: "Entity", iri: "http://e/A" });
  });

  it("a_changed_preview_is_shown_again_before_it_applies", async () => {
    const fix = { title: title("Remove Import"), kind: { type: "Change" as const, components: 1 } };
    const applied: unknown[] = [];
    const calls = setup((cmd, args) => {
      if (cmd === "preview_quick_fix") return preview({ key: `p-${(args as { fix: string }).fix}` });
      if (cmd === "diagnostics_by_id") return [diagnostic(fix, "k2")];
      if (cmd === "apply_quick_fix") {
        applied.push(args);
        if (applied.length === 1) throw changedError;
      }
      return undefined;
    });
    const running = runFix(ws!, diagnostic(fix), 0);
    await until(() => question() !== null);
    // A single change goes without a question, but not once it changed.
    const asked = question();
    expect(asked?.type === "preview" && asked.changed).toBe(true);
    expect(applied).toHaveLength(1);
    if (asked?.type === "preview") asked.resolve(true);
    expect(await running).toBe(true);
    expect(calls.filter((c) => c === "preview_quick_fix")).toHaveLength(2);
    expect(applied).toEqual([
      expect.objectContaining({ fix: "k", preview: "p-k" }),
      expect.objectContaining({ fix: "k2", preview: "p-k2" }),
    ]);
  });

  it("a_fix_changed_since_the_menu_is_shown_as_it_is_now", async () => {
    const fix = { title: title("Remove Import"), kind: { type: "Change" as const, components: 1 } };
    const applied: unknown[] = [];
    setup((cmd, args) => {
      if (cmd === "preview_quick_fix") {
        if ((args as { fix: string }).fix === "k") throw changedError;
        return preview({ key: "p2" });
      }
      if (cmd === "diagnostics_by_id") return [diagnostic(fix, "k2")];
      if (cmd === "apply_quick_fix") applied.push(args);
      return undefined;
    });
    const running = runFix(ws!, diagnostic(fix), 0);
    await until(() => question() !== null);
    const asked = question();
    expect(asked?.type === "preview" && asked.changed).toBe(true);
    if (asked?.type === "preview") asked.resolve(true);
    expect(await running).toBe(true);
    expect(applied).toEqual([expect.objectContaining({ fix: "k2", preview: "p2" })]);
  });

  it("a_fix_no_longer_offered_says_so_and_changes_nothing", async () => {
    const calls = setup((cmd) => {
      if (cmd === "preview_quick_fix") throw changedError;
      if (cmd === "diagnostics_by_id") return [];
      return undefined;
    });
    const done = await runFix(ws!, diagnostic({ title: title("Remove Import"), kind: { type: "Change", components: 1 } }), 0);
    expect(done).toBe(false);
    expect(ws!.notice?.text).toEqual(FIX_GONE);
    expect(calls).not.toContain("apply_quick_fix");
  });

  it("a_refused_fix_is_reported_once_and_not_planned_again", async () => {
    const calls = setup((cmd) => {
      if (cmd === "preview_quick_fix") return preview();
      if (cmd === "apply_quick_fix") throw { diagnostics: [], code: "Rejected", message: foreign("refused"), rejection: null, field: null, unsaved: null, path: null };
      return undefined;
    });
    const done = await runFix(ws!, diagnostic({ title: title("Remove Import"), kind: { type: "Change", components: 1 } }), 0);
    expect(done).toBe(false);
    expect(ws!.error).toBe("refused");
    expect(calls.filter((c) => c === "preview_quick_fix")).toHaveLength(1);
    expect(calls.filter((c) => c === "apply_quick_fix")).toHaveLength(1);
  });

  it("disabling_a_rule_is_one_undoable_step", async () => {
    const calls = setup(() => undefined);
    ws!.project = { revision: 4, root: "/p", documents: [], current: 3, name: "p", has_settings: true };
    const done = await switchRuleOff(ws!, diagnostic({ title: title("Remove Import"), kind: { type: "Change", components: 1 } }));
    expect(done).toBe(true);
    expect(calls).toContain("set_diagnostic_rule");
    expect(calls.indexOf("undo_state")).toBeGreaterThan(calls.indexOf("set_diagnostic_rule"));
  });

  it("enabling_a_rule_right_after_disabling_it_restores_its_severity", async () => {
    const asked: unknown[] = [];
    setup((cmd, args) => {
      if (cmd === "set_diagnostic_rule") asked.push(args);
      return undefined;
    });
    ws!.project = { revision: 4, root: "/p", documents: [], current: 3, name: "p", has_settings: true };
    const d = { ...diagnostic({ title: title("Remove Import"), kind: { type: "Change", components: 1 } }), severity: "Info" as const };
    await switchRuleOff(ws!, d);
    ws!.notice?.action?.();
    await until(() => asked.length === 2);
    expect(asked).toEqual([
      { rule: "r", enabled: false, severity: null },
      { rule: "r", enabled: true, severity: "Info" },
    ]);
  });

  type Entries = ReturnType<typeof problemMenu>;
  /** The entry `label` of `list` or of its submenus. */
  const entryNamed = (list: Entries, label: string): Entries[number] | undefined => {
    for (const e of list) {
      if ((e.kind === "item" || e.kind === "submenu") && e.label === label) return e;
      const below = e.kind === "submenu" ? entryNamed(e.items, label) : undefined;
      if (below) return below;
    }
    return undefined;
  };
  const choose = (list: Entries, label: string) => {
    const entry = entryNamed(list, label);
    if (entry?.kind !== "item") throw new Error(`no entry ${label}`);
    entry.run();
  };

  it("problem_menu_lists_fixes_and_settings_actions", () => {
    setup(() => undefined);
    const d = diagnostic({ title: title("Remove Import"), kind: { type: "Change", components: 1 } });
    // Separators as "—", headings as "# " and their text.
    const shown = (list: Entries) => list.map((e) => (e.kind === "separator" ? "—" : e.kind === "heading" ? `# ${e.label}` : e.label));
    ws!.project = { revision: 4, root: "/p", documents: [], current: 3, name: "p", has_settings: true };
    const menu = problemMenu(ws!, [d]);
    expect(shown(menu)).toEqual(["Remove Import", "—", "Go to Source", "Configure Rule", "—", "Copy Message"]);
    const rule = entryNamed(menu, "Configure Rule");
    if (rule?.kind !== "submenu") throw new Error("no submenu");
    expect(shown(rule.items)).toEqual(["Suppress Here", "Suppress in File", "Disable Rule r", "—", "Edit Rule Settings…"]);
    // Every entry has a sign; that of a fix tells an error from the rest.
    expect([...menu, ...rule.items].filter((e) => (e.kind === "item" || e.kind === "submenu") && !e.icon)).toEqual([]);
    expect(menu[0]).toMatchObject({ tone: "Warning" });
    expect(problemMenu(ws!, [{ ...d, severity: "Error" }])[0]).toMatchObject({ tone: "Error" });
    choose(menu, "Edit Rule Settings…");
    expect([ws!.settingsOpen, ws!.settingsPage, ws!.settingsRule]).toEqual([true, "inspections", "r"]);
    ws!.settingsOpen = false;
    // Several problems: each under a heading of its message; one without a fix says so.
    const two = problemMenu(ws!, [d, { ...d, id: "d2", fixes: [], suppressible: false }]);
    expect(shown(two).filter((l) => l.startsWith("#") || l === "Configure Rule" || l === "No Quick Fixes")).toEqual([
      expect.stringMatching(/^# /),
      "Configure Rule",
      expect.stringMatching(/^# /),
      "No Quick Fixes",
      "Configure Rule",
    ]);
    expect(entryNamed(two, "No Quick Fixes")).toMatchObject({ disabled: true });
    expect(entryNamed(problemMenu(ws!, [{ ...d, suppressible: false }]), "Suppress Here")).toMatchObject({ disabled: true, title: "Can Only Be Suppressed in the Whole File" });
    // The source text itself needs no way to it.
    expect(entryNamed(problemMenu(ws!, [d], true), "Go to Source")).toBeUndefined();
    ws!.project = { revision: 4, root: "/p/a.ttl", documents: [], current: 3, name: "a.ttl", has_settings: false };
    expect(shown(problemMenu(ws!, [d]))).toEqual(["Remove Import", "—", "Go to Source", "—", "Copy Message"]);
  });

  it("the_menu_of_a_problem_keeps_further_fixes_below_more", async () => {
    const applied: unknown[] = [];
    setup((cmd, args) => {
      if (cmd === "preview_quick_fix") return preview();
      if (cmd === "apply_quick_fix") applied.push(args);
      return undefined;
    });
    const fix = (name: string) => ({ title: title(name), kind: { type: "Change", components: 1 } as const, key: name, name });
    const d = { ...diagnostic({ title: title("a"), kind: { type: "Change", components: 1 } }), fixes: ["a", "b", "c", "d"].map(fix) };
    const menu = problemMenu(ws!, [d]);
    const names = (list: Entries) => list.map((e) => (e.kind === "separator" ? "—" : e.label));
    expect(names(menu).slice(0, 3)).toEqual(["a", "More Quick Fixes (3)", "—"]);
    expect(names(problemMenu(ws!, [{ ...d, fixes: d.fixes.slice(0, 3) }])).slice(0, 3)).toEqual(["a", "More Quick Fixes (2)", "—"]);
    const more = menu[1];
    if (more.kind !== "submenu") throw new Error("no submenu");
    expect(names(more.items)).toEqual(["b", "c", "d"]);
    choose(menu, "d");
    await until(() => applied.length === 1);
    expect(applied[0]).toMatchObject({ id: "d1", fix: "d" });
    // Two need no further level.
    expect(names(problemMenu(ws!, [{ ...d, fixes: d.fixes.slice(0, 2) }])).slice(0, 3)).toEqual(["a", "b", "—"]);
  });

  it("go_to_source_asks_for_the_problem_by_its_id", async () => {
    const calls = setup((cmd) => (cmd === "file_target" ? { type: "Text", path: "catalog.xml" } : undefined));
    const d = diagnostic({ title: title("Remove Import"), kind: { type: "Change", components: 1 } });
    // Also a place a row of a view stands for.
    const row = { ...location, range: { start: 4, end: 9 }, anchor: { type: "Row" as const, axiom: { doc: 3, key: 1 }, iri: null, literal: null }, view: { type: "Entity" as const, iri: "http://e/A" } };
    choose(problemMenu(ws!, [{ ...d, locations: [row] }]), "Go to Source");
    expect(ws!.pendingReveal).toMatchObject({ view: { type: "Ontology", doc: 3 }, text: { id: "d1", related: null } });
    expect(ws!.tab(ws!.active)?.mode).toBe("source");
    // A file that is no ontology opens at its line.
    choose(problemMenu(ws!, [{ ...d, locations: [{ ...location, doc: null, file: "/p/catalog.xml" }] }]), "Go to Source");
    await until(() => calls.includes("file_target"));
    // Without a place in the text it is off and says why.
    for (const locations of [[], [location]]) {
      expect(entryNamed(problemMenu(ws!, [{ ...d, locations }]), "Go to Source")).toMatchObject({ disabled: true, title: "No Place in the Source Text" });
    }
  });

  it("a_refused_suppression_is_reported", async () => {
    setup((cmd) => {
      if (cmd === "suppress_diagnostic") throw new Error("Settings Are Read-Only");
      return undefined;
    });
    ws!.project = { revision: 4, root: "/p", documents: [], current: 3, name: "p", has_settings: true };
    choose(problemMenu(ws!, [diagnostic({ title: title("Remove Import"), kind: { type: "Change", components: 1 } })]), "Suppress in File");
    await until(() => ws!.error === "Settings Are Read-Only");
  });

  it("a_menu_of_a_closed_project_changes_nothing", async () => {
    const calls = setup(() => undefined);
    const w = ws!;
    w.project = { revision: 4, root: "/p", documents: [], current: 3, name: "p", has_settings: true };
    const placed = { ...diagnostic({ title: title("Remove Import"), kind: { type: "Change", components: 1 } }), locations: [{ ...location, range: { start: 4, end: 9 } }] };
    const menu = problemMenu(w, [placed]);
    const old = w.session;
    w.session = new ProjectSession(w);
    old.end();
    const before = calls.length;
    for (const label of ["Remove Import", "Go to Source", "Suppress Here", "Suppress in File", "Disable Rule r", "Edit Rule Settings…"]) choose(menu, label);
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(calls.slice(before)).toEqual([]);
    expect([w.settingsOpen, w.pendingReveal]).toEqual([false, null]);
  });

  it("the_menu_of_a_problem_opens_the_page_of_its_rule", async () => {
    app.info = { ...app.info, developer: true };
    const opened: unknown[] = [];
    setup((cmd, args) => {
      if (cmd === "open_link") opened.push(args);
      return undefined;
    });
    const d = { ...diagnostic({ title: title("Remove Import"), kind: { type: "Change", components: 1 } }), rule: "import.unused" };
    const more = problemMenu(ws!, [d]).find((e) => e.kind === "item" && e.label === "Learn More");
    if (more?.kind === "item") more.run();
    await until(() => opened.length > 0);
    expect(opened).toEqual([{ href: "http://127.0.0.1:4321/noesis/problems/import-unused/" }]);
  });
});

describe("quick fixes at marks", () => {
  const unexpected = () => { throw new Error("unexpected choice"); };
  const mark = (ids: string) => {
    const span = document.createElement("span");
    if (ids !== "") span.dataset.problems = ids;
    return span;
  };
  const withFix = (id: string): Diagnostic => ({ ...diagnostic({ title: title("Remove Import"), kind: { type: "Change", components: 1 } }), id });
  const withoutFix = (id: string): Diagnostic => ({ ...withFix(id), fixes: [] });

  it("the_ids_of_marks_are_read_once_each", () => {
    expect(problemIds([mark("d1 d2"), mark("d2"), mark("")])).toEqual(["d1", "d2"]);
    expect(problemIds([])).toEqual([]);
  });

  it("show_pins_the_problems_of_the_marks", () => {
    setup(() => undefined);
    const pinned: string[][] = [];
    showFixesAt([mark("d1 d2"), mark("d2")], (_, ids) => pinned.push(ids));
    showFixesAt([mark("")], (_, ids) => pinned.push(ids));
    expect(pinned).toEqual([["d1", "d2"]]);
  });

  it("the_first_fix_runs_at_once_only_when_it_is_the_only_one", async () => {
    const applied: unknown[] = [];
    setup((cmd, args) => {
      if (cmd === "diagnostics_by_id") return [withoutFix("d1"), withFix("d2")];
      if (cmd === "preview_quick_fix") return preview();
      if (cmd === "apply_quick_fix") applied.push(args);
      return undefined;
    });
    await applyFirstFixAt(ws!, () => [mark("d1 d2")], unexpected);
    await until(() => applied.length === 1);
    expect(applied[0]).toMatchObject({ id: "d2", fix: "k" });
  });

  it("several_fixes_are_shown_before_one_is_applied", async () => {
    const calls = setup((cmd) => cmd === "diagnostics_by_id" ? [withFix("d1"), withFix("d2")] : undefined);
    const shown: string[][] = [];
    await applyFirstFixAt(ws!, () => [mark("d1 d2")], (_, ids) => void shown.push(ids));
    expect(shown).toEqual([["d1", "d2"]]);
    expect(calls).not.toContain("preview_quick_fix");
  });

  it("the_choice_of_fixes_shows_at_the_mark_as_it_is_drawn_now", async () => {
    let marks = [mark("d1 d2")];
    setup((cmd) => {
      if (cmd !== "diagnostics_by_id") return undefined;
      // Drawn anew while the core looks the problems up.
      marks = [mark("d9"), mark("d2")];
      return [withFix("d1"), withFix("d2")];
    });
    const shown: HTMLElement[] = [];
    await applyFirstFixAt(ws!, () => marks, (element) => void shown.push(element));
    expect(shown).toEqual([marks[1]]);
  });

  it("a_late_diagnostic_cannot_start_a_fix_in_the_next_project", async () => {
    let answer!: (value: Diagnostic[]) => void;
    const calls = setup((cmd) => cmd === "diagnostics_by_id" ? new Promise((resolve) => (answer = resolve)) : undefined);
    const w = ws!;
    const running = applyFirstFixAt(w, () => [mark("d1")], unexpected);
    await until(() => answer !== undefined);
    const old = w.session;
    w.session = new ProjectSession(w);
    old.end();
    answer([withFix("d1")]);
    await running;
    expect(calls).not.toContain("preview_quick_fix");
  });

  it("apply_first_without_a_fix_says_so", async () => {
    setup((cmd) => (cmd === "diagnostics_by_id" ? [withoutFix("d1")] : undefined));
    await applyFirstFixAt(ws!, () => [mark("d1")], unexpected);
    expect(noticeText(ws)).toBe("No Quick Fixes");
  });

  it("apply_first_on_problems_that_are_gone_says_so", async () => {
    setup((cmd) => (cmd === "diagnostics_by_id" ? [] : undefined));
    await applyFirstFixAt(ws!, () => [mark("d1")], unexpected);
    expect(noticeText(ws)).toBe("Problem No Longer Exists");
  });

  it("the_bulb_of_a_problem_that_went_says_so", async () => {
    let now = [withFix("d1")];
    setup((cmd) => (cmd === "diagnostics_by_id" ? now : undefined));
    const shown: HTMLElement[] = [];
    const marks = [mark("d9"), mark("d1")];
    await showFixesOf(ws!, ["d1"], () => marks, (element) => void shown.push(element));
    expect(shown).toEqual([marks[1]]);
    // Another row meanwhile: nothing opens there, and the problem is not called gone.
    await showFixesOf(ws!, ["d1"], () => [mark("d9")], unexpected);
    expect(noticeText(ws)).not.toBe("Problem No Longer Exists");
    now = [];
    await showFixesOf(ws!, ["d1"], () => marks, unexpected);
    expect(noticeText(ws)).toBe("Problem No Longer Exists");
  });

  it("the_bulbs_popup_does_not_open_once_the_user_went_on", async () => {
    let answer!: (value: Diagnostic[]) => void;
    setup((cmd) => (cmd === "diagnostics_by_id" ? new Promise((resolve) => (answer = resolve)) : undefined));
    const running = showFixesOf(ws!, ["d1"], () => [mark("d1")], unexpected);
    await until(() => answer !== undefined);
    document.body.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
    answer([withFix("d1")]);
    await running;
  });

  it("the_choices_around_show_when_the_problems_here_have_no_fix", async () => {
    setup((cmd) => (cmd === "diagnostics_by_id" ? [withoutFix("d1"), withFix("d2")] : undefined));
    const marks = [mark("d1"), mark("d2")];
    const shown: [HTMLElement, string[]][] = [];
    await applyFirstFixAt(ws!, () => [marks[0]], (element, ids) => void shown.push([element, ids]), () => marks);
    expect(shown).toEqual([[marks[0], ["d1", "d2"]]]);
  });

  it("the_first_fix_neither_runs_nor_says_there_is_none_once_the_user_went_on", async () => {
    for (const found of [[diagnostic({ title: title("Remove Import"), kind: { type: "Change", components: 1 } })], [], [withoutFix("d1")]]) {
      let answer!: (value: Diagnostic[]) => void;
      const calls = setup((cmd) => (cmd === "diagnostics_by_id" ? new Promise((resolve) => (answer = resolve)) : cmd === "preview_quick_fix" ? preview() : undefined));
      const w = ws!;
      const running = applyFirstFixAt(w, () => [mark("d1")], unexpected);
      await until(() => answer !== undefined);
      document.body.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
      answer(found);
      await running;
      expect(calls).not.toContain("preview_quick_fix");
      expect(calls).not.toContain("apply_quick_fix");
      expect(noticeText(w)).toBe("");
      w.stop();
    }
  });

  it.each(["a key", "a click"])("a_preview_does_not_open_once_the_user_went_on: %s", async (way) => {
    let answer!: (plan: QuickFixPreview) => void;
    const calls = setup((cmd) => (cmd === "preview_quick_fix" ? new Promise((resolve) => (answer = resolve)) : undefined));
    const running = runFix(ws!, diagnostic({ title: title("Remove Prefixes"), kind: { type: "Change", components: 3 } }), 0);
    await until(() => answer !== undefined);
    document.body.dispatchEvent(way === "a key" ? new KeyboardEvent("keydown", { key: "x", bubbles: true }) : new PointerEvent("pointerdown", { bubbles: true }));
    answer(preview({ confirm: true }));
    expect(await running).toBe(false);
    expect(question()).toBeNull();
    expect(calls).not.toContain("apply_quick_fix");
  });

  it("a_refused_fix_is_reported_once_the_user_went_on", async () => {
    let refuse!: (error: unknown) => void;
    const fix = { title: title("Remove Import"), kind: { type: "Change" as const, components: 1 } };
    setup((cmd) => {
      if (cmd === "preview_quick_fix") return preview();
      if (cmd === "apply_quick_fix") return new Promise((_resolve, reject) => (refuse = reject));
      return cmd === "diagnostics_by_id" ? [diagnostic(fix, "k2")] : undefined;
    });
    const running = runFix(ws!, diagnostic(fix), 0);
    await until(() => refuse !== undefined);
    document.body.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
    refuse(changedError);
    expect(await running).toBe(false);
    expect(question()).toBeNull();
    expect(ws!.error).toBe("changed");
  });

  it("a_fix_whose_title_words_it_otherwise_now_is_still_the_same_one", async () => {
    const kind = { type: "Change" as const, components: 1 };
    const now = diagnostic({ title: title("Keep “long… b”"), name: "b", kind }, "k3");
    now.fixes.unshift({ title: title("Keep “long…”"), name: "a", kind, key: "k2" });
    const planned: unknown[] = [];
    setup((cmd, args) => {
      if (cmd === "diagnostics_by_id") return [now];
      if (cmd !== "preview_quick_fix") return undefined;
      const { fix } = args as { fix: string };
      planned.push(fix);
      if (fix === "k") throw changedError;
      return preview();
    });
    const running = runFix(ws!, diagnostic({ title: title("Keep “long…”"), name: "b", kind }), 0);
    await until(() => question() !== null);
    expect(planned).toEqual(["k", "k3"]);
    // The question says what is done now.
    expect(question()?.title).toEqual(title("Keep “long… b”"));
    ws!.dialog.find("quickfixPreview")?.value.resolve(null);
    expect(await running).toBe(false);
  });

  it("a_failing_lookup_is_reported", async () => {
    setup((cmd) => {
      if (cmd === "diagnostics_by_id") throw new Error("Problem Gone");
      return undefined;
    });
    await applyFirstFixAt(ws!, () => [mark("d1")], unexpected);
    expect(ws!.error).toBe("Problem Gone");
  });
});
