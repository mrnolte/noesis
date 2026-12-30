// The problems of a tab, its pills and the problem area of a pinned popup take an answer only for what is shown now,
// take the focus only where the user still is, and leave Enter on a button to that button.

import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { flushSync, tick } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { app } from "../actions/platform.svelte";
import type { Diagnostic, QuickFixPreview, ViewProblem } from "../api/bindings";
import { foreign } from "../i18n/i18n.svelte";
import { Workspace } from "../shell/workspace.svelte";
import ProblemArea from "./ProblemArea.svelte";
import ProblemPills from "./ProblemPills.svelte";
import { TabProblems } from "./problems.svelte";
import { cleanUp, mountTest } from "../../test/helpers";
import { reactive } from "../../test/state.svelte";

let ws: Workspace | null = null;
afterEach(() =>
  cleanUp({
    afterUnmount: () => {
      ws?.stop();
      ws = null;
      vi.restoreAllMocks();
    },
  }),
);

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((yes) => (resolve = yes));
  return { promise, resolve };
}

async function settle() {
  await tick();
  await new Promise((resolve) => setTimeout(resolve, 5));
  await tick();
}

function setup(handler: (cmd: string, args: unknown) => unknown): Workspace {
  mockIPC((cmd, args) => handler(cmd, args) ?? null, { shouldMockEvents: true });
  mockWindows("main");
  ws = new Workspace();
  return ws;
}

const preview = (): QuickFixPreview => ({ key: "p", files: [], label: foreign("Fix"), added: [], removed: [], other: [], warnings: [], confirm: false });

function diagnostic(id: string, severity: Diagnostic["severity"] = "Warning"): Diagnostic {
  return {
    id,
    rule: "r",
    severity,
    locations: [],
    message: foreign(id),
    detail: null,
    related: [],
    suppressible: true,
    fixes: [{ title: foreign("Fix"), kind: { type: "Change", components: 1 }, key: "k" }],
  };
}

const problem = (id: string, severity: ViewProblem["severity"] = "Warning"): ViewProblem => ({
  id,
  rule: "r",
  severity,
  value_type_path: null,
  counted: true,
  anchor: { type: "Entity", iri: "http://e/A", doc: 1 },
});

/** The problems of a tab as the core answers them; `set` makes the tab take a newer answer. */
async function tabProblems(counted: ViewProblem[]) {
  const tab = new TabProblems();
  let answer = { revision: 4, partial: false, problems: counted };
  const set = async (next: ViewProblem[], revision: number) => {
    answer = { revision, partial: false, problems: next };
    await tab.load(() => ({ type: "Entity", iri: "http://e/A" }));
  };
  return { tab, set, answer: () => answer };
}

describe("problem pills", () => {
  /** Pills of a tab whose problems the core answers with `problems.answer()`, lists with `lists`. */
  async function pills(counted: ViewProblem[], lists: (ids: string[]) => unknown, onopen: (ids: string[]) => void = () => {}) {
    let problems: Awaited<ReturnType<typeof tabProblems>> | null = null;
    setup((cmd, args) => {
      if (cmd === "view_problems") return problems?.answer();
      if (cmd === "diagnostics_by_id") return lists((args as { ids: string[] }).ids);
      return null;
    });
    problems = await tabProblems(counted);
    await problems.set(counted, 4);
    mountTest(ProblemPills, { target: document.body, props: { problems: problems.tab, onjump: () => {}, onstep: () => {}, onopen } });
    flushSync();
    await settle();
    return problems;
  }

  it("an_older_list_of_a_pill_does_not_replace_the_newer_one", async () => {
    const first = deferred<Diagnostic[]>();
    const second = deferred<Diagnostic[]>();
    let asked = 0;
    const problems = await pills([problem("d1")], () => (++asked === 1 ? first.promise : second.promise));
    document.querySelector(".wrap")!.dispatchEvent(new Event("pointerenter", { bubbles: true }));
    await settle();
    // A new revision while the list is open asks again.
    await problems.set([problem("d1"), problem("d2")], 5);
    await settle();
    expect(asked).toBe(2);
    second.resolve([diagnostic("new")]);
    await settle();
    expect(document.querySelector(".pop")?.textContent).toContain("new");
    first.resolve([diagnostic("old")]);
    await settle();
    expect(document.querySelector(".pop")?.textContent).toContain("new");
    expect(document.querySelector(".pop")?.textContent).not.toContain("old");
  });

  it("a_problem_with_two_places_in_the_view_counts_and_lists_once", async () => {
    const asked: string[][] = [];
    const elsewhere: ViewProblem = { ...problem("d1"), anchor: { type: "Entity", iri: "http://e/B", doc: 1 } };
    // As the core answers: a diagnostic for each id asked for.
    await pills([problem("d1"), elsewhere, problem("d2")], (ids) => {
      asked.push(ids);
      return ids.map((id) => diagnostic(id));
    });
    document.querySelector(".wrap")!.dispatchEvent(new Event("pointerenter", { bubbles: true }));
    await settle();
    expect(asked).toEqual([["d1", "d2"]]);
    expect([...document.querySelectorAll(".pop .item > .msg")].map((m) => m.textContent?.trim())).toEqual(["d1", "d2"]);
    expect(document.querySelector(".pill")?.textContent?.trim()).toBe("2");
  });

  it("one_pill_counts_every_severity_and_opens_its_problems", async () => {
    const opened: string[][] = [];
    await pills([problem("i", "Info"), problem("w1"), problem("w2"), problem("e", "Error")], (ids) => ids.map((id) => diagnostic(id)), (ids) => opened.push(ids));
    const [pill, ...others] = [...document.querySelectorAll<HTMLButtonElement>(".pill")];
    expect(others).toHaveLength(0);
    expect([...pill.querySelectorAll(".n")].map((n) => n.textContent?.trim())).toEqual(["1", "2", "1"]);
    expect(pill.getAttribute("aria-label")).toBe("1 Error, 2 Warnings, 1 Information");
    pill.click();
    // The most severe first: the window goes to the first it can show.
    expect(opened).toEqual([["e", "w1", "w2", "i"]]);
  });

  it("information_alone_shows_but_there_is_nothing_to_step_to", async () => {
    await pills([problem("i", "Info")], () => []);
    expect(document.querySelector(".pill")?.textContent?.trim()).toBe("1");
    const steps = [...document.querySelectorAll<HTMLButtonElement>(".pp > button")];
    expect(steps.map((b) => b.disabled)).toEqual([true, true]);
  });

  it("a_failed_older_list_does_not_empty_the_newer_one", async () => {
    let asked = 0;
    const first = deferred<Diagnostic[]>();
    const problems = await pills([problem("d1")], () =>
      ++asked === 1 ? first.promise.then(() => Promise.reject(new Error("gone"))) : [diagnostic("new")],
    );
    document.querySelector(".wrap")!.dispatchEvent(new Event("pointerenter", { bubbles: true }));
    await settle();
    await problems.set([problem("d1"), problem("d2")], 5);
    await settle();
    expect(document.querySelector(".pop")?.textContent).toContain("new");
    first.resolve([]);
    await settle();
    expect(document.querySelector(".pop")?.textContent).toContain("new");
  });

  it("a_list_that_failed_is_asked_again_when_the_pill_opens_again", async () => {
    let asked = 0;
    await pills([problem("d1")], () => (++asked === 1 ? Promise.reject(new Error("gone")) : [diagnostic("d1")]));
    const wrap = document.querySelector(".wrap")!;
    wrap.dispatchEvent(new Event("pointerenter", { bubbles: true }));
    await settle();
    expect(document.querySelector(".pop")).toBeNull();
    wrap.dispatchEvent(new Event("pointerleave", { bubbles: true }));
    wrap.dispatchEvent(new Event("pointerenter", { bubbles: true }));
    await settle();
    expect(asked).toBe(2);
    expect(document.querySelector(".pop")?.textContent).toContain("d1");
  });
});

describe("problem area of a pinned popup", () => {
  it("takes_the_focus_when_its_diagnostics_come_after_it_opened", async () => {
    const found = deferred<Diagnostic[]>();
    const space = setup((cmd) => (cmd === "diagnostics_by_id" ? found.promise : null));
    mountTest(ProblemArea, { target: document.body, props: { ws: space, ids: ["d1"], revision: 4, pinned: true } });
    flushSync();
    await settle();
    found.resolve([diagnostic("d1")]);
    await settle();
    const box = document.querySelector(".pa");
    expect(box).not.toBeNull();
    expect(document.activeElement).toBe(box);
  });

  it("shows_beside_the_chosen_fix_what_it_warns_of", async () => {
    const answers: Record<string, unknown> = {
      diagnostics_by_id: [diagnostic("d1")],
      preview_quick_fix: { ...preview(), warnings: [foreign("isPartOf exists already")] },
    };
    const space = setup((cmd) => answers[cmd]);
    mountTest(ProblemArea, { target: document.body, props: { ws: space, ids: ["d1"], revision: 4, pinned: true } });
    await vi.waitFor(() => expect(document.querySelector(".note.warn")?.textContent?.trim()).toBe("isPartOf exists already"));
  });

  it("a_menu_opened_with_the_pointer_takes_the_keys_from_the_area", async () => {
    const two = diagnostic("d1");
    two.fixes.push({ ...two.fixes[0], title: foreign("Other"), key: "k2" });
    const space = setup((cmd) => (cmd === "diagnostics_by_id" ? [two] : null));
    space.project = { revision: 4, root: "/p", documents: [], current: null, name: "p", has_settings: true };
    let closed = 0;
    mountTest(ProblemArea, { target: document.body, props: { ws: space, ids: ["d1"], revision: 4, pinned: true, onclose: () => closed++ } });
    await vi.waitFor(() => expect(document.querySelector(".sbtn")).not.toBeNull());
    await settle();
    const button = document.querySelector<HTMLElement>(".sbtn")!;
    const key = (name: string) => {
      document.activeElement!.dispatchEvent(new KeyboardEvent("keydown", { key: name, bubbles: true, cancelable: true }));
      flushSync();
    };
    // As where a press does not give a button the focus.
    const open = () => {
      document.querySelector<HTMLElement>(".pa")!.focus();
      button.dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 1 }));
      flushSync();
      expect(document.querySelector('[role="menu"]')).not.toBeNull();
    };
    const chosen = () => document.querySelector(".fix.sel")?.textContent;
    const before = chosen();
    expect(before).toContain("Fix");
    open();
    key("ArrowDown");
    expect(chosen()).toBe(before);
    const entries = [...document.querySelectorAll('[role="menuitem"]')];
    expect(document.activeElement).toBe(entries[0]);
    key("Escape");
    open();
    key("ArrowUp");
    expect(document.activeElement).toBe(entries.length > 0 ? [...document.querySelectorAll('[role="menuitem"]')].at(-1) : null);
    key("Escape");
    open();
    key("Escape");
    expect(document.querySelector('[role="menu"]')).toBeNull();
    expect(closed).toBe(0);
  });

  it("suppressing_names_each_problem_and_acts_on_the_one_chosen", async () => {
    const calls: [string, unknown][] = [];
    const found = [diagnostic("d1"), { ...diagnostic("d2"), rule: "r2" }];
    const space = setup((cmd, args) => {
      calls.push([cmd, args]);
      return cmd === "diagnostics_by_id" ? found : null;
    });
    space.project = { revision: 4, root: "/p", documents: [], current: null, name: "p", has_settings: true };
    let closed = 0;
    const props = reactive({ ws: space, ids: ["d1", "d2"], revision: 4, pinned: true, onclose: () => closed++ });
    mountTest(ProblemArea, { target: document.body, props });
    await vi.waitFor(() => expect(document.querySelector(".sbtn")).not.toBeNull());
    const open = () => {
      document.querySelector<HTMLElement>(".sbtn")!.click();
      flushSync();
    };
    const texts = (selector: string) => [...document.querySelectorAll(`.menu-pop ${selector}`)].map((e) => e.textContent?.trim());
    open();
    expect(texts(".mlab")).toEqual(["d1", "d2"]);
    expect(texts(".mi").filter((text) => text?.includes("Disable"))).toEqual(["Disable Rule r", "Disable Rule r2"]);
    [...document.querySelectorAll<HTMLElement>(".menu-pop .mi")].filter((e) => e.textContent?.includes("Suppress Here"))[1].click();
    await settle();
    expect(calls.filter(([cmd]) => cmd === "suppress_diagnostic").map(([, args]) => args)).toEqual([{ id: "d2", scope: "Here" }]);
    expect(closed).toBe(1);
    // One problem needs no heading.
    found.pop();
    props.revision = 5;
    await settle();
    open();
    expect(texts(".mlab")).toEqual([]);
  });

  it("a_problem_with_a_fix_is_not_left_behind_more", async () => {
    const without = (id: string) => ({ ...diagnostic(id), fixes: [] });
    const space = setup((cmd) => (cmd === "diagnostics_by_id" ? [without("d1"), without("d2"), without("d3"), diagnostic("d4")] : null));
    mountTest(ProblemArea, { target: document.body, props: { ws: space, ids: ["d1", "d2", "d3", "d4"], revision: 4, pinned: true } });
    await settle();
    const shown = () => [...document.querySelectorAll(".pd .ph")].map((e) => e.textContent?.match(/d\d/)?.[0]);
    // The first is the one the popup was asked for at.
    expect(shown()).toEqual(["d1", "d4", "d2"]);
    document.querySelector<HTMLElement>(".more")!.click();
    flushSync();
    expect(shown()).toEqual(["d1", "d4", "d2", "d3"]);
  });

  it("leaves_the_focus_where_the_user_went_while_its_diagnostics_came", async () => {
    const found = deferred<Diagnostic[]>();
    const space = setup((cmd) => (cmd === "diagnostics_by_id" ? found.promise : null));
    const elsewhere = document.createElement("input");
    document.body.append(elsewhere);
    mountTest(ProblemArea, { target: document.body, props: { ws: space, ids: ["d1"], revision: 4, pinned: true } });
    flushSync();
    await settle();
    elsewhere.focus();
    found.resolve([diagnostic("d1")]);
    await settle();
    expect(document.activeElement).toBe(elsewhere);
  });

  it("leaves_the_focus_alone_when_the_user_went_elsewhere_and_came_back", async () => {
    const found = deferred<Diagnostic[]>();
    const space = setup((cmd) => (cmd === "diagnostics_by_id" ? found.promise : null));
    const editor = document.createElement("input");
    const elsewhere = document.createElement("input");
    document.body.append(editor, elsewhere);
    editor.focus();
    mountTest(ProblemArea, { target: document.body, props: { ws: space, ids: ["d1"], revision: 4, pinned: true } });
    flushSync();
    await settle();
    elsewhere.focus();
    editor.focus();
    found.resolve([diagnostic("d1")]);
    await settle();
    expect(document.activeElement).toBe(editor);
  });

  it("enter_on_a_button_inside_is_the_buttons_not_a_quick_fix", async () => {
    const calls: string[] = [];
    const space = setup((cmd) => {
      calls.push(cmd);
      if (cmd === "diagnostics_by_id") return [diagnostic("d1")];
      if (cmd === "preview_quick_fix") return preview();
      return null;
    });
    space.project = { root: "/p", name: "p", has_settings: true, revision: 4, current: 1, documents: [] };
    mountTest(ProblemArea, { target: document.body, props: { ws: space, ids: ["d1"], revision: 4, pinned: true } });
    flushSync();
    await settle();
    const button = document.querySelector<HTMLButtonElement>(".sbtn");
    if (!button) throw new Error("no suppress button");
    button.focus();
    const enter = new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true });
    button.dispatchEvent(enter);
    await settle();
    expect(calls).not.toContain("preview_quick_fix_apply");
    expect(calls).not.toContain("apply_quick_fix");
    expect(enter.defaultPrevented).toBe(false);
  });

  it("related_places_are_listed_once_and_open_at_their_target", async () => {
    const d = diagnostic("d1");
    const at = (line: number) => ({
      file: "/p/other.ttl", line, column: 1, range: null, doc: 3, axiom: null, anchor: null,
      view: { type: "Ontology" as const, doc: 3 },
    });
    d.locations = [at(1)];
    d.related = [at(1), at(12), at(12)];
    const space = setup((cmd) => cmd === "diagnostics_by_id" ? [d] : null);
    const jump = vi.spyOn(space, "revealProblem").mockImplementation(() => {});
    mountTest(ProblemArea, { target: document.body, props: { ws: space, ids: ["d1"], revision: 4, pinned: true } });
    await settle();
    const links = document.querySelectorAll<HTMLButtonElement>(".pa .related");
    expect(links).toHaveLength(1);
    expect(links[0].textContent).toContain("other.ttl:12");
    links[0].click();
    expect(jump).toHaveBeenCalledWith(expect.objectContaining({ view: at(12).view }));
  });

  it("enter_on_the_area_applies_the_chosen_fix", async () => {
    const calls: string[] = [];
    const space = setup((cmd) => {
      calls.push(cmd);
      if (cmd === "diagnostics_by_id") return [diagnostic("d1")];
      if (cmd === "preview_quick_fix") return preview();
      return null;
    });
    vi.spyOn(space, "loadUndo").mockResolvedValue(undefined);
    mountTest(ProblemArea, { target: document.body, props: { ws: space, ids: ["d1"], revision: 4, pinned: true } });
    flushSync();
    await settle();
    const box = document.querySelector<HTMLElement>(".pa");
    if (!box) throw new Error("no area");
    box.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
    await settle();
    expect(calls).toContain("apply_quick_fix");
  });

  it("the_key_beside_the_first_fix_works_in_the_pinned_popup", async () => {
    const applied: string[] = [];
    const space = setup((cmd, args) => {
      if (cmd === "diagnostics_by_id") return [diagnostic("d1"), diagnostic("d2")];
      if (cmd === "apply_quick_fix") applied.push((args as { id: string }).id);
      return cmd === "preview_quick_fix" ? preview() : null;
    });
    vi.spyOn(space, "loadUndo").mockResolvedValue(undefined);
    mountTest(ProblemArea, { target: document.body, props: { ws: space, ids: ["d1", "d2"], revision: 4, pinned: true } });
    await settle();
    const area = document.querySelector(".pa")!;
    area.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true }));
    area.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", altKey: true, shiftKey: true, bubbles: true, cancelable: true }));
    await settle();
    expect(applied).toEqual(["d1"]);
  });

  it("the_chosen_fix_stays_chosen_when_another_goes_and_none_takes_its_place", async () => {
    const applied: string[] = [];
    let found = [diagnostic("d1"), diagnostic("d2"), diagnostic("d3")];
    const space = setup((cmd, args) => {
      if (cmd === "diagnostics_by_id") return found;
      if (cmd === "apply_quick_fix") applied.push((args as { id: string }).id);
      return cmd === "preview_quick_fix" ? preview() : null;
    });
    vi.spyOn(space, "loadUndo").mockResolvedValue(undefined);
    const props = reactive({ ws: space, ids: ["d1", "d2", "d3"], revision: 4, pinned: true });
    mountTest(ProblemArea, { target: document.body, props });
    await settle();
    const press = async (name: string) => {
      document.querySelector(".pa")!.dispatchEvent(new KeyboardEvent("keydown", { key: name, bubbles: true, cancelable: true }));
      await settle();
    };
    const chosen = () => document.querySelector(".fix.sel")?.closest(".pd")?.querySelector(".ph")?.textContent ?? "none";
    await press("ArrowDown");
    expect(chosen()).toContain("d2");
    found = found.slice(1);
    props.revision = 5;
    await settle();
    expect(chosen()).toContain("d2");
    found = found.slice(1);
    props.revision = 6;
    await settle();
    // The third stands now where the chosen one was.
    expect(chosen()).toBe("none");
    await press("Enter");
    expect(applied).toEqual([]);
    await press("ArrowDown");
    await press("Enter");
    expect(applied).toEqual(["d3"]);
  });

  /** The popup with two problems; the addresses it opened, and its links by their names. */
  async function links() {
    const opened: unknown[] = [];
    const space = setup((cmd, args) => {
      if (cmd === "diagnostics_by_id") return [{ ...diagnostic("d1"), rule: "import.unused" }, { ...diagnostic("d2"), rule: "owl.deprecated-usage" }];
      if (cmd === "open_link") opened.push((args as { href: string }).href);
      return null;
    });
    mountTest(ProblemArea, { target: document.body, props: { ws: space, ids: ["d1", "d2"], revision: 4, pinned: true } });
    await settle();
    expect(document.querySelectorAll(".pd")).toHaveLength(2);
    return { opened, found: [...document.querySelectorAll<HTMLElement>(".pd [role=link]")] };
  }

  it("learn_more_opens_the_page_of_the_rule", async () => {
    app.info = { ...app.info, developer: true };
    const { opened, found } = await links();
    expect(found.map((link) => link.getAttribute("aria-label"))).toEqual(["Learn More: d1", "Learn More: d2"]);
    found[1].click();
    await settle();
    expect(opened).toEqual(["http://127.0.0.1:4321/noesis/problems/owl-deprecated-usage/"]);
  });

  it("learn_more_is_hidden_without_a_website", async () => {
    expect((await links()).found).toEqual([]);
  });
});

describe("problems of a tab", () => {
  it("an_answer_after_dispose_marks_nothing", async () => {
    const answer = deferred<{ revision: number; partial: boolean; problems: ViewProblem[] }>();
    setup((cmd) => (cmd === "view_problems" ? answer.promise : null));
    const tab = new TabProblems();
    const pending = tab.load(() => ({ type: "Entity", iri: "http://e/A" }));
    tab.dispose();
    answer.resolve({ revision: 4, partial: false, problems: [problem("late")] });
    await pending;
    expect(tab.all).toEqual([]);
  });
});
