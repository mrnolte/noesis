import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { tick } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import { quickFixes } from "../actions/edit";
import type { Diagnostic, ListedGroup, ProblemOrder, ProblemSource, Severity, SeverityCounts, TaskStatusDto } from "../api/bindings";
import { foreign, msg, worded } from "../i18n/i18n.svelte";
import { uiSettings } from "../settings.svelte";
import { Workspace } from "../shell/workspace.svelte";
import { ToolLayout } from "./layout.svelte";
import ProblemsTool from "./ProblemsTool.svelte";
import { cleanUp, emitCore, mountTest, noticeText, pressAt, uiSettingsOf, until, windowKeys } from "../../test/helpers";

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

let ws: Workspace | null = null;

afterEach(() => cleanUp({ afterUnmount: () => {
  ws?.stop();
  ws = null;
  noRules = false;
  stand = 1;
  pageWaits = lookupWaits = groupWaits = null;
  machine = "Machine";
  gone = false;
  checked = false;
  positioned = true;
  extraGroups = [];
  names = null;
} }));

const place = (file: string, line: number) => ({ file, line, column: 1, range: null, doc: 3, axiom: null, anchor: null, view: null });

function diagnostic(n: number, severity: Diagnostic["severity"] = "Warning"): Diagnostic {
  // Problem 1 has a quick fix, the others none.
  const fixes = n === 1 ? [{ title: foreign("Fix It"), kind: { type: "Change" as const, components: 1 }, key: "k", name: "k" }] : [];
  return { id: `d${n}`, rule: n === 2 ? "unlisted.rule" : "r", severity, locations: [place("/p/a.ttl", n)], message: foreign(`Problem ${n}`), detail: null, related: [], fixes, suppressible: true };
}

/** The names the core gives entities, with their short forms; `null`: none. */
let names: Record<string, [string, string]> | null = null;

/** Groups beyond the one of a.ttl: file, document, warnings. */
let extraGroups: [string, number | null, number][] = [];

/** Where the core says a problem is, and how often it was asked. */
let spot: unknown = { type: "Gone" };
let spots = 0;

/** Whether the core fails to name the rules. */
let noRules = false;

/** The state of the lists of the core, and what its pages and its lookups by id wait for. */
let stand = 1;
let pageWaits: Promise<void> | null = null;
let lookupWaits: Promise<void> | null = null;
/** Whether the check of a window mounted while it ran is over. */
let checked = false;
/** Whether the problems have their places in the texts. */
let positioned = true;
/** Whether the core knows none of the problems looked up by id. */
let gone = false;

/** What the core's answer with groups waits for, the name it gives the entity Machine, and the ids looked up. */
let groupWaits: Promise<void> | null = null;
let machine = "Machine";
const looked: string[][] = [];
/** The groups the core made, whose places are their numbers, and whether each answer had groups. */
const numbers: string[] = [];
const sent: boolean[] = [];

/** The groups the core makes of `sources`: every file has its three problems, `lookup` says of each what it is. */
function groupsOf(sources: ProblemSource[], order: ProblemOrder, lookup: typeof diagnostic): ListedGroup[] {
  const own = (path: string | undefined) => {
    const base = path === undefined || path === "/p/a.ttl" ? 0 : 100 * (1 + extraGroups.findIndex(([f]) => path === `/p/${f}`));
    return [1, 2, 3].map((n) => `d${base + n}`);
  };
  const ids = sources.flatMap((source) => {
    if (source.type === "Ids") return gone ? [] : source.ids;
    if (source.type === "Group") return own(source.key.type === "File" ? source.key.path : undefined);
    return ["/p/a.ttl", ...extraGroups.map(([f]) => `/p/${f}`)].flatMap(own);
  });
  const found = [...new Set(ids)].map((id) => ({ id, d: lookup(Number(id.slice(1))) }));
  const group = (key: ListedGroup["key"], own: typeof found, name?: string): ListedGroup[] => {
    const count = (severity: Severity) => own.filter(({ d }) => d.severity === severity).length;
    const counts = { error: count("Error"), warning: count("Warning"), weak_warning: count("WeakWarning"), info: count("Info") };
    return own.length > 0 ? [{ key, entity: name ?? null, counts, ids: own.map(({ id }) => id) }] : [];
  };
  if (order === "Given") return group({ type: "All" }, found);
  if (order === "Severity") {
    return (["Error", "Warning", "WeakWarning", "Info"] as const).flatMap((severity) => group({ type: "Severity", severity }, found.filter(({ d }) => d.severity === severity)));
  }
  const iri = (d: Diagnostic) => (d.locations[0].view?.type === "Entity" ? d.locations[0].view.iri : null);
  const iris = new Set(found.map(({ d }) => iri(d)).filter((of) => of !== null));
  return [...iris, null].flatMap((of) => group({ type: "Entity", iri: of }, found.filter(({ d }) => iri(d) === of), of === null ? undefined : machine));
}

/** The filters the window asked the core with. */
const asked: { text?: string | null }[] = [];
/** The filters the groups of the foreground tabs were asked with. */
const tabAsked: { text?: string | null }[] = [];

async function mountTool(partial: boolean, calls: string[] = [], counts: Partial<SeverityCounts> = {}, lookup = diagnostic, before: (space: Workspace) => void = () => {}) {
  spots = 0;
  looked.length = 0;
  asked.length = 0;
  tabAsked.length = 0;
  mockIPC(
    (cmd, args) => {
      calls.push(cmd);
      if (cmd === "entity_names" && names !== null) {
        const known = names;
        return { revision: 4, settled: true, names: (args as { iris: string[] }).iris.map((iri) => ({ text: known[iri][0], short: known[iri][1], shared: null, own: true })) };
      }
      if (cmd === "view_problems") {
        // The view of :Machine counts d5 (twice: two tokens) and d6; d7 stands in its Usages, uncounted.
        const p = (id: string, counted: boolean) => ({ id, rule: "r", severity: "Warning", anchor: { type: "Document", doc: 3 }, counted });
        return { revision: 4, partial: false, problems: [p("d6", true), p("d5", true), p("d6", true), p("d7", false)] };
      }
      if (cmd === "diagnostics_by_id") {
        const ids = gone ? [] : (args as { ids: string[] }).ids;
        looked.push(ids);
        const found = ids.map((id) => lookup(Number(id.slice(1))));
        return lookupWaits ? lookupWaits.then(() => found) : found;
      }
      if (cmd === "problem_groups") {
        const { sources, order, known } = args as { sources: ProblemSource[]; order: ProblemOrder; known: number | null };
        const groups = groupsOf(sources, order, lookup);
        // As the core: groups the window has are not sent again.
        const text = JSON.stringify(groups);
        if (!numbers.includes(text)) numbers.push(text);
        const made = numbers.indexOf(text);
        sent.push(made !== known);
        const answer = { revision: 3 + stand, stand, partial: partial && !checked, made, groups: made === known ? null : groups };
        return groupWaits ? groupWaits.then(() => answer) : answer;
      }
      if (cmd === "view_problem_group") {
        // As the core: what the view counts (d6, d5), once each, searched in the message.
        const filter = (args as { filter: { text?: string | null } }).filter;
        tabAsked.push(filter);
        const needle = filter.text?.toLowerCase() ?? "";
        const items = [6, 5].map((n) => diagnostic(n)).filter((d) => worded(d.message).toLowerCase().includes(needle));
        return { revision: 4, partial: false, counts: { error: 0, warning: items.length, weak_warning: 0, info: 0 }, items };
      }
      if (cmd === "problem_summary") {
        asked.push((args as { filter: { text?: string | null } }).filter);
        const group = (file: string, doc: number | null, warning: number) => ({
          key: { type: "File", path: `/p/${file}`, doc },
          title: file,
          counts: { error: 0, warning, weak_warning: 0, info: 0, ...counts },
        });
        return { revision: 3 + stand, stand, partial: partial && !checked, positioned, groups: [group("a.ttl", 3, 3), ...extraGroups.map(([file, doc, n]) => group(file, doc, n))] };
      }
      if (cmd === "request_close") return true;
      if (cmd === "rule_catalog" && noRules) return Promise.reject({ code: "Internal", message: foreign("no rules") });
      if (cmd === "rule_catalog") return [{ id: "g", title: foreign("Group"), switchable: true, rules: [{ id: "r", title: foreign("Rule of the Test") }] }];
      if (cmd === "problem_spot") {
        spots++;
        return Promise.resolve(spot).then((at) => ({ revision: 3 + stand, stand, spot: at }));
      }
      if (cmd === "problem_group_of") {
        // The core knows the place: here a file system with case.
        const path = (args as { path: string }).path;
        return { type: "File", path: `/p/${path}`, doc: path === "a.ttl" ? 3 : null };
      }
      if (cmd === "problem_page") {
        // Each group its own problems: a.ttl d1 to d3, the others from d100 on.
        const key = (args as { key: { type: string; path?: string } }).key;
        const base = key.path === undefined || key.path === "/p/a.ttl" ? 0 : 100 * (1 + extraGroups.findIndex(([f]) => key.path === `/p/${f}`));
        const page = { revision: 3 + stand, stand, total: 3, items: [1, 2, 3].map((n) => lookup(base + n)) };
        return pageWaits ? pageWaits.then(() => page) : page;
      }
      return null;
    },
    { shouldMockEvents: true },
  );
  mockWindows("main");
  ws = new Workspace();
  ws.openTool = () => {};
  ws.listen();
  ws.project = { revision: 4, root: "/p", documents: [], current: 3, name: "p", has_settings: true };
  before(ws);
  mountTest(ProblemsTool, { target: document.body, props: { ws, layout: new ToolLayout() } });
  windowKeys(ws);
  await until(() => document.querySelector(".grp") !== null);
}

describe("problems tool", () => {
  it("found_problems_show_while_the_check_goes_on", async () => {
    await mountTool(true);
    // What is found shows, a bar says the check goes on; no skeleton in place of the list.
    expect(document.querySelector('[role="progressbar"]')).not.toBeNull();
    expect(document.querySelector(".grp")?.textContent).toContain("a.ttl");
  });

  it("the_counts_of_a_group_show_the_sign_and_name_of_their_severity", async () => {
    await mountTool(false, [], { error: 2, warning: 1, weak_warning: 3, info: 1 });
    const counts = [...document.querySelectorAll('.grp .cnts [role="img"]')];
    expect(counts.map((c) => c.getAttribute("aria-label"))).toEqual(["2 Errors", "1 Warning", "3 Weak Warnings", "1 Information"]);
    expect(counts.map((c) => c.getAttribute("title"))).toEqual(counts.map((c) => c.getAttribute("aria-label")));
    expect(counts.map((c) => c.textContent)).toEqual(["2", "1", "3", "1"]);
    expect(counts.every((c) => c.querySelector("svg") !== null)).toBe(true);
    // An error and a warning differ without their color.
    expect(counts[0].querySelector("svg")?.innerHTML).not.toBe(counts[1].querySelector("svg")?.innerHTML);
  });

  it("the_sign_of_a_problem_names_its_severity", async () => {
    await mountTool(false);
    await until(() => document.querySelector(".pr") !== null);
    expect(document.querySelector('.pr [role="img"]')?.getAttribute("aria-label")).toBe("Warning");
  });

  it("no_bar_once_the_check_is_done", async () => {
    await mountTool(false);
    expect(document.querySelector('[role="progressbar"]')).toBeNull();
  });

  it("the_list_fills_the_window_so_it_scrolls", async () => {
    await mountTool(false);
    await until(() => document.querySelector(".tree .viewport") !== null);
    // The tree is positioned to fill the body of the tool window, not left at its content's height.
    expect(document.querySelector('[role="tree"]')).not.toBeNull();
  });

  it("same_groups_do_not_redraw_rows", async () => {
    const calls: string[] = [];
    await mountTool(false, calls);
    const first = document.querySelector(".grp");
    await emitCore("DiagnosticsChanged", { revision: 4, added: [], removed: [], changed: [], all: true });
    await until(() => calls.filter((c) => c === "problem_summary").length > 1);
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(document.querySelector(".grp")).toBe(first);
  });

  it("the_eye_shows_and_hides_the_severities", async () => {
    await mountTool(false);
    const eye = document.querySelector<HTMLButtonElement>('button[aria-label="Show in Problems"]')!;
    expect(eye.classList.contains("on")).toBe(false);
    eye.click();
    await tick();
    const entry = (label: string) => [...document.querySelectorAll<HTMLElement>(".menu-pop .mi")].find((e) => e.querySelector(".t")?.textContent === label)!;
    const names = ["Errors", "Warnings", "Weak Warnings", "Information"];
    expect(names.map((name) => entry(name).getAttribute("aria-checked"))).toEqual(["true", "true", "true", "true"]);
    expect(entry("Errors").getAttribute("role")).toBe("menuitemcheckbox");
    expect(new Set(names.map((name) => entry(name).querySelector("svg")?.innerHTML)).size).toBe(4);
    entry("Warnings").click();
    await tick();
    // One severity off: the filter names the others. The menu stays for the next one, and the eye says that not all show.
    expect(ws?.problemsUi.severities).toEqual(["Error", "WeakWarning", "Info"]);
    expect(entry("Warnings").getAttribute("aria-checked")).toBe("false");
    for (const name of ["Errors", "Weak Warnings"]) entry(name).click();
    await tick();
    expect(ws?.problemsUi.severities).toEqual(["Info"]);
    // The last one stays: a list of nothing helps no one, and all of them at once would come as a surprise.
    entry("Information").click();
    await tick();
    expect(ws?.problemsUi.severities).toEqual(["Info"]);
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
    await tick();
    expect(document.querySelector(".menu-pop")).toBeNull();
    expect(document.querySelector('button[aria-label="Show in Problems"]')?.classList.contains("on")).toBe(true);
    // A chip says so also where the eye does not show, and brings them back.
    const chip = [...document.querySelectorAll(".fchip")].find((c) => c.textContent?.includes("Severities"))!;
    expect(chip.querySelector(".fmain")?.getAttribute("title")).toBe("Information");
    chip.querySelector<HTMLButtonElement>('[aria-label="Show Everything"]')!.click();
    await tick();
    expect(ws?.problemsUi.severities).toEqual([]);
    expect(document.querySelector(".fchip")).toBeNull();
    expect(document.querySelector('button[aria-label="Show in Problems"]')?.classList.contains("on")).toBe(false);
  });

  it.each(["the last severity switched on again", "the button of the chip"])("a_chip_that_goes_hands_the_focus_on: %s", async (way) => {
    await mountTool(false);
    ws!.problemsUi.severities = ["Error", "WeakWarning", "Info"];
    await until(() => document.querySelector(".fchip") !== null);
    const button = document.querySelector<HTMLButtonElement>(way.includes("button") ? ".fchip .fx" : ".fchip .fmain")!;
    button.focus();
    button.click();
    if (!way.includes("button")) {
      await until(() => document.querySelector(".menu-pop")?.contains(document.activeElement) ?? false);
      [...document.querySelectorAll<HTMLElement>(".menu-pop .mi")].find((e) => e.textContent?.includes("Warnings"))!.click();
    }
    await until(() => document.querySelector(".fchip") === null);
    await tick();
    expect(document.querySelector('[data-tool="problems"]')?.contains(document.activeElement)).toBe(true);
  });

  it("rules_show_their_ids_when_their_names_cannot_be_had", async () => {
    noRules = true;
    await mountTool(false);
    await until(() => document.querySelectorAll(".pr > .msg").length >= 3);
    ws!.problemsUi.rules = true;
    await until(() => document.querySelector(".pr .rule")?.textContent === "r");
    // Switched on again, the names are asked for again.
    noRules = false;
    ws!.problemsUi.rules = false;
    await until(() => document.querySelector(".pr .rule") === null);
    ws!.problemsUi.rules = true;
    await until(() => document.querySelector(".pr .rule")?.textContent === "Rule of the Test");
  });

  it("the_names_of_rules_show_when_asked_for_as_the_settings_name_them", async () => {
    await mountTool(false);
    await until(() => document.querySelectorAll(".pr > .msg").length >= 3);
    expect(document.querySelector(".pr .rule")).toBeNull();
    document.querySelector<HTMLButtonElement>('button[aria-label="Show in Problems"]')!.click();
    await tick();
    const names = [...document.querySelectorAll<HTMLElement>(".menu-pop .mi")].find((e) => e.textContent?.includes("Show Rule Names"))!;
    expect(names.getAttribute("aria-checked")).toBe("false");
    names.click();
    await until(() => document.querySelector(".pr .rule")?.textContent === "Rule of the Test");
    expect(ws?.problemsUi.rules).toBe(true);
    // A problem of no rule the settings list keeps its id.
    expect(document.querySelectorAll(".pr .rule")[1].textContent).toBe("unlisted.rule");
  });

  it("the_menu_of_the_window_has_the_files_as_a_submenu_and_no_severities", async () => {
    await mountTool(false);
    document.querySelector<HTMLButtonElement>('[aria-label="Problems Options"]')!.click();
    await tick();
    const items = [...document.querySelectorAll(".menu-pop .mi")];
    expect(items.map((e) => e.textContent?.trim())).toEqual(["Show Problems of Files of", "View Mode", "Move To", "HideShift+Esc"]);
    expect(items.slice(0, 3).every((e) => e.getAttribute("aria-haspopup") === "menu")).toBe(true);
  });

  it("foreground_filter_lists_what_the_foreground_tabs_show", async () => {
    await mountTool(false);
    if (!ws) throw new Error("no workspace");
    ws.openTab({ type: "entity", iri: "http://e/Machine" }, "Machine", "Class");
    // The editor is split: a text of a.ttl on the right; both are in the foreground.
    ws.openToTheRight({ type: "file", path: "a.ttl" }, "a.ttl", "File");
    await tick();
    const button = document.querySelector<HTMLButtonElement>('button[aria-label="Filter by the Foreground Tabs"]');
    expect(button?.getAttribute("aria-pressed")).toBe("false");
    button?.click();
    await until(() => document.querySelectorAll(".grp").length === 2);
    expect(ws.problemsUi.foreground).toBe(true);
    const groups = [...document.querySelectorAll(".grp")].map((g) => g.querySelector(".gt")?.textContent);
    expect(groups).toEqual(["Machine", "a.ttl"]);
    // The view: what its pills count, once each, in its order; not the problem of its Usages.
    await until(() => document.querySelectorAll(".pr > .msg").length >= 2);
    const first = [...document.querySelectorAll(".pr > .msg")].slice(0, 2).map((m) => m.textContent);
    expect(first).toEqual(["Problem 6", "Problem 5"]);
    expect(document.body.textContent).not.toContain("Problem 7");
  });

  it("foreground_views_that_share_a_problem_each_list_it", async () => {
    await mountTool(false);
    if (!ws) throw new Error("no workspace");
    // Two views side by side whose problems are the same: each group lists them, one row each.
    ws.openTab({ type: "entity", iri: "http://e/Machine" }, "Machine", "Class");
    ws.openToTheRight({ type: "entity", iri: "http://e/Asset" }, "Asset", "Class");
    await tick();
    document.querySelector<HTMLButtonElement>('button[aria-label="Filter by the Foreground Tabs"]')?.click();
    await until(() => document.querySelectorAll(".grp").length === 2);
    await until(() => document.querySelectorAll(".pr > .msg").length === 4);
    const keys = [...document.querySelectorAll<HTMLElement>(".item")].map((n) => n.dataset.key);
    expect(new Set(keys).size).toBe(keys.length);
    // Selecting the row in one group selects it there only.
    const rows = [...document.querySelectorAll<HTMLElement>(".pr")];
    rows[0].click();
    await tick();
    expect(rows.filter((r) => r.classList.contains("sel")).length).toBe(1);
  });

  it("problems_group_of_the_editor_is_found_by_key", async () => {
    // Two files that differ in case only, as a file system with case allows: the tab's group is its own.
    extraGroups = [["A.ttl", null, 7], ["notes.md", null, 1]];
    await mountTool(false);
    if (!ws) throw new Error("no workspace");
    ws.openTab({ type: "file", path: "A.ttl" }, "A.ttl", "File");
    ws.problemsUi.foreground = true;
    await until(() => document.querySelectorAll(".grp").length === 1);
    expect(document.querySelector(".grp")?.textContent).toContain("7");
    extraGroups = [];
  });

  it("foreground_filter_without_tabs_says_so", async () => {
    await mountTool(false);
    if (!ws) throw new Error("no workspace");
    ws.problemsUi.foreground = true;
    await until(() => document.querySelector(".empty") !== null);
    expect(document.querySelector(".empty")?.textContent?.trim()).toBe("No Tabs in the Foreground");
  });

  it("ctrl_f_searches_the_problems", async () => {
    await mountTool(false);
    // Ctrl+F in the window opens the search line; what is typed goes to the core once typing pauses.
    pressAt(document.querySelector('[role="tree"]'), { key: "f", ctrlKey: true, bubbles: true });
    await until(() => document.querySelector<HTMLInputElement>('input[placeholder="Filter Problems"]') !== null);
    const input = document.querySelector<HTMLInputElement>('input[placeholder="Filter Problems"]');
    if (!input) throw new Error("no search line");
    input.value = "literal";
    input.dispatchEvent(new Event("input", { bubbles: true }));
    await until(() => asked.some((f) => f.text === "literal"));
    expect(document.body.textContent).toContain("3 found");
  });

  it("search_in_the_foreground_tabs", async () => {
    await mountTool(false);
    if (!ws) throw new Error("no workspace");
    ws.openTab({ type: "entity", iri: "http://e/Machine" }, "Machine", "Class");
    ws.problemsUi.foreground = true;
    await until(() => document.querySelectorAll(".pr > .msg").length === 2);
    pressAt(document.querySelector('[role="tree"]'), { key: "f", ctrlKey: true, bubbles: true });
    await until(() => document.querySelector<HTMLInputElement>('input[placeholder="Filter Problems"]') !== null);
    const input = document.querySelector<HTMLInputElement>('input[placeholder="Filter Problems"]');
    if (!input) throw new Error("no search line");
    input.value = "problem 5";
    input.dispatchEvent(new Event("input", { bubbles: true }));
    await until(() => document.querySelectorAll(".pr > .msg").length === 1);
    expect(document.querySelector(".pr > .msg")?.textContent).toBe("Problem 5");
    // The core searched, with the text as typed; the window does not search itself.
    expect(tabAsked.some((f) => f.text === "problem 5")).toBe(true);
  });
});

describe("a problem asked for from an editor", () => {
  const selected = () => document.querySelector(".pr.sel > .msg")?.textContent ?? null;
  const note = () => document.querySelector(".note")?.textContent?.trim() ?? null;

  it("grouping_keeps_every_problem_including_those_without_an_entity", async () => {
    await mountTool(false, [], {}, (n) => {
      const d = diagnostic(n, n === 1 ? "Error" : "Warning");
      d.locations[0].view = n === 3 ? null : { type: "Entity", iri: "http://e/Machine" };
      return d;
    });
    const titles = () => [...document.querySelectorAll(".gt")].map((e) => e.textContent);
    ws!.problemGrouping = "severity";
    await until(() => titles().includes("Errors") && titles().includes("Warnings"));
    ws!.problemGrouping = "entity";
    await until(() => titles().includes("Machine") && titles().includes("No Entity"));
    expect(document.querySelectorAll(".pr > .msg")).toHaveLength(3);
    ws!.problemGrouping = "file";
    await until(() => titles().includes("a.ttl"));
  });

  it("the_pill_limits_the_list_to_its_ids_until_cleared", async () => {
    await mountTool(false);
    ws!.showCountedProblems(["d3", "d1", "d3"], "Machine");
    const rows = () => [...document.querySelectorAll(".pr > .msg")].map((e) => e.textContent);
    await until(() => rows().length === 2);
    expect(rows()).toEqual(["Problem 3", "Problem 1"]);
    ws!.pillFilter = null;
    await until(() => rows().length > 2);
  });

  const titles = () => [...document.querySelectorAll(".gt")].map((e) => e.textContent);
  const chips = () => [...document.querySelectorAll(".fchip .fl")].map((e) => e.textContent);
  const messages = () => [...document.querySelectorAll(".pr > .msg")].map((e) => e.textContent);
  const changed = (revision: number) => emitCore("DiagnosticsChanged", { revision, added: [], removed: [], changed: [], all: true });

  /** All that shows from now on, as the page tells its changes. */
  function watched<T>(look: () => T): T[] {
    const seen: T[] = [];
    const observer = new MutationObserver(() => seen.push(look()));
    observer.observe(document.body, { childList: true, subtree: true, characterData: true });
    return seen;
  }

  it("a_new_state_keeps_the_groups_the_selection_and_a_jump", async () => {
    await mountTool(false, [], {}, (n) => diagnostic(n, n === 1 || (n === 2 && stand > 1) ? "Error" : "Warning"));
    ws!.problemGrouping = "severity";
    await until(() => titles().includes("Errors"));
    [...document.querySelectorAll<HTMLElement>(".pr")].find((row) => row.textContent?.includes("Problem 2"))!.click();
    await until(() => selected() === "Problem 2");
    // The groups of the new state take their time; Problem 2 is an error by then.
    const seen = watched(titles);
    let go!: () => void;
    groupWaits = new Promise((resolve) => (go = resolve));
    stand = 2;
    await changed(5);
    await sleep(250);
    expect(selected()).toBe("Problem 2");
    go();
    await until(() => document.querySelector(".grp .cnts")?.textContent === "2");
    await until(() => selected() === "Problem 2");
    expect(seen.flat().filter((title) => title === "a.ttl")).toEqual([]);
    // A jump asked for while they are on their way finds its row in the groups that come.
    groupWaits = new Promise((resolve) => (go = resolve));
    stand = 3;
    spot = { type: "Listed", id: "d3", group: { type: "File", path: "/p/a.ttl", doc: 3 }, index: 2 };
    await changed(6);
    await sleep(200);
    ws!.showProblems(["d3"]);
    await sleep(20);
    go();
    await until(() => selected() === "Problem 3");
    expect(titles()).toEqual(["Errors", "Warnings"]);
  });

  it("another_order_keeps_the_selected_problem", async () => {
    await mountTool(false);
    await until(() => messages().length === 3);
    document.querySelectorAll<HTMLElement>(".pr")[1].click();
    for (const order of ["severity", "entity", "file"] as const) {
      ws!.problemGrouping = order;
      await until(() => titles()[0] === { severity: "Warnings", entity: "No Entity", file: "a.ttl" }[order]);
      await until(() => selected() === "Problem 2");
    }
  });

  it("groups_by_entity_have_the_names_of_the_core_and_follow_them", async () => {
    await mountTool(false, [], {}, (n) => {
      const d = diagnostic(n);
      d.locations[0].view = n === 3 ? null : { type: "Entity", iri: "http://e/#X1" };
      return d;
    });
    machine = "machine tool";
    ws!.problemGrouping = "entity";
    await until(() => titles().join() === "machine tool,No Entity");
    const seen = watched(titles);
    const before = looked.length;
    // Told apart once the index is there, and named otherwise with other settings: the rows stay.
    machine = "machine tool (e)";
    await emitCore("EntityIndexReady", { revision: 4 });
    await until(() => titles()[0] === "machine tool (e)");
    machine = "e:X1";
    await emitCore("NamesChanged", { revision: 4 });
    await until(() => titles()[0] === "e:X1");
    expect(seen.every((now) => now.length === 2)).toBe(true);
    expect(messages()).toHaveLength(3);
    expect(looked).toHaveLength(before);
  });

  it("the_same_groups_are_not_sent_again_and_their_rows_stay", async () => {
    await mountTool(false);
    ws!.problemGrouping = "entity";
    await until(() => titles()[0] === "No Entity" && messages().length === 3);
    await sleep(20);
    const seen = watched(titles);
    const [answers, looks] = [sent.length, looked.length];
    // The index tells names apart, and they are as they were.
    await emitCore("EntityIndexReady", { revision: 4 });
    await until(() => sent.length === answers + 1);
    await sleep(20);
    expect(sent.at(-1)).toBe(false);
    expect(seen).toEqual([]);
    expect(messages()).toHaveLength(3);
    expect(looked).toHaveLength(looks);
  });

  it("the_end_of_a_check_brings_the_rows_of_the_same_groups_anew", async () => {
    await mountTool(true, [], {}, (n) => ({ ...diagnostic(n), message: foreign(`Problem ${n}${checked ? " checked" : ""}`) }));
    for (const order of ["severity", "entity"] as const) {
      checked = false;
      await changed(4);
      ws!.problemGrouping = order;
      await until(() => titles()[0] === { severity: "Warnings", entity: "No Entity" }[order]);
      await until(() => messages().join() === "Problem 1,Problem 2,Problem 3");
      await sleep(200);
      checked = true;
      await changed(4);
      await until(() => messages().join() === "Problem 1 checked,Problem 2 checked,Problem 3 checked");
    }
  });

  const expanded = () => [...document.querySelectorAll(".grp")].map((group) => group.getAttribute("aria-expanded"));
  const press = (title: string) => [...document.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.title.startsWith(title))!.click();

  it("closing_all_groups_of_a_pill_leaves_other_lists_as_they_are", async () => {
    await mountTool(false, [], {}, (n) => diagnostic(n, n === 1 ? "Error" : "Warning"));
    ws!.problemGrouping = "severity";
    await until(() => titles().join() === "Errors,Warnings");
    document.querySelectorAll<HTMLElement>(".grp")[0].click();
    await until(() => expanded().join() === "false,true");
    const saved = JSON.stringify(ws!.problemsUi);
    // The groups of a pill are open, whatever is closed elsewhere.
    ws!.showCountedProblems(["d1", "d2"], "Machine");
    await until(() => messages().join() === "Problem 1,Problem 2");
    expect(expanded()).toEqual(["true", "true"]);
    press("Collapse All");
    await tick();
    expect(expanded()).toEqual(["false", "false"]);
    ws!.showCountedProblems(["d1", "d3"], "Asset");
    await until(() => messages().join() === "Problem 1,Problem 3");
    expect(expanded()).toEqual(["true", "true"]);
    document.querySelectorAll<HTMLElement>(".grp")[1].click();
    await tick();
    expect(expanded()).toEqual(["true", "false"]);
    expect(JSON.stringify(ws!.problemsUi)).toBe(saved);
    ws!.pillFilter = null;
    await until(() => titles().length === 2 && expanded().join() === "false,true");
  });

  it("closing_all_groups_of_the_foreground_tabs_leaves_other_lists_as_they_are", async () => {
    extraGroups = [["b.ttl", 4, 3]];
    await mountTool(false);
    ws!.openTab({ type: "file", path: "a.ttl" }, "a.ttl", "File");
    ws!.problemsUi.foreground = true;
    await until(() => titles().join() === "a.ttl" && messages().length === 3);
    press("Collapse All");
    await tick();
    expect(expanded()).toEqual(["false"]);
    expect(ws!.problemsUi).toMatchObject({ collapsed: [], allCollapsed: {} });
    ws!.problemsUi.foreground = false;
    await until(() => titles().length === 2);
    expect(expanded()).toEqual(["true", "true"]);
    // Nor do all closed there close them here, and it ends with the filter.
    press("Collapse All");
    ws!.problemsUi.foreground = true;
    await until(() => titles().join() === "a.ttl" && expanded().join() === "true");
    expect(ws!.problemsUi.allCollapsed).toEqual({ file: [] });
    extraGroups = [];
  });

  it("a_group_opened_or_closed_in_the_foreground_tabs_after_closing_all_stays_so_without_them", async () => {
    extraGroups = [["b.ttl", 4, 3]];
    await mountTool(false);
    await until(() => titles().length === 2);
    ws!.openTab({ type: "file", path: "a.ttl" }, "a.ttl", "File");
    ws!.problemsUi.collapsed = ["/p/a.ttl"];
    for (const open of [true, false]) {
      ws!.problemsUi.foreground = true;
      await until(() => titles().join() === "a.ttl");
      press("Collapse All");
      await tick();
      document.querySelector<HTMLElement>(".grp")!.click();
      await tick();
      expect(expanded()).toEqual(["true"]);
      if (!open) {
        document.querySelector<HTMLElement>(".grp")!.click();
        await tick();
      }
      ws!.problemsUi.foreground = false;
      await until(() => titles().length === 2);
      expect(expanded()).toEqual([String(open), "true"]);
    }
    extraGroups = [];
  });

  it("all_groups_closed_ends_once_each_is_open_again", async () => {
    extraGroups = [["b.ttl", 4, 3]];
    await mountTool(false);
    await until(() => titles().length === 2);
    ws!.problemsUi.collapsed = ["/p/a.ttl"];
    press("Collapse All");
    await tick();
    for (const at of [0, 1]) document.querySelectorAll<HTMLElement>(".grp")[at].click();
    await tick();
    expect(expanded()).toEqual(["true", "true"]);
    expect(ws!.problemsUi).toMatchObject({ collapsed: [], allCollapsed: {} });
    // One that comes now is open.
    extraGroups = [["b.ttl", 4, 3], ["c.ttl", 5, 3]];
    stand = 2;
    await changed(5);
    await until(() => titles().length === 3);
    expect(expanded()).toEqual(["true", "true", "true"]);
    extraGroups = [];
  });

  it("all_groups_closed_goes_on_while_a_filter_hides_some", async () => {
    const more: typeof extraGroups = [["b.ttl", 4, 3]];
    const hidden: [string, () => void, () => void][] = [
      ["severities", () => (ws!.problemsUi.severities = ["Warning"]), () => (ws!.problemsUi.severities = [])],
      ["ontologies", () => ws!.setToolScope("problems", { mode: "Current", chosen: [] }), () => ws!.setToolScope("problems", { mode: "All", chosen: [] })],
    ];
    extraGroups = more;
    await mountTool(false);
    for (const [what, hide, show] of hidden) {
      await until(() => titles().length === 2);
      press("Collapse All");
      extraGroups = [];
      hide();
      await until(() => titles().length === 1);
      document.querySelector<HTMLElement>(".grp")!.click();
      await tick();
      expect(expanded(), what).toEqual(["true"]);
      extraGroups = more;
      show();
      await until(() => titles().length === 2);
      expect(expanded(), what).toEqual(["true", "false"]);
      document.querySelectorAll<HTMLElement>(".grp")[1].click();
      await tick();
      expect(ws!.problemsUi.allCollapsed, `${what}: all are to be seen and open`).toEqual({});
    }
    extraGroups = [];
  });

  it("all_groups_closed_goes_on_until_the_check_found_every_group", async () => {
    await mountTool(true);
    press("Collapse All");
    await tick();
    document.querySelector<HTMLElement>(".grp")!.click();
    await tick();
    expect(expanded()).toEqual(["true"]);
    checked = true;
    extraGroups = [["b.ttl", 4, 3]];
    stand = 2;
    await changed(5);
    await until(() => titles().length === 2);
    expect(expanded()).toEqual(["true", "false"]);
    extraGroups = [];
  });

  it("all_groups_closed_goes_on_while_the_places_or_the_language_targets_are_to_come", async () => {
    const targets: TaskStatusDto = { id: 1, parent: null, title: msg("task-check-targets"), kind: "Index", priority: "Low", cancellable: false, state: "Running", progress: null, step: null, eta_ms: null, docs: [], fetches: null };
    const late: [string, () => void, () => void][] = [
      ["places", () => (positioned = false), () => (positioned = true)],
      ["targets", () => (ws!.tasks = [targets]), () => (ws!.tasks = [])],
    ];
    await mountTool(false);
    for (const [what, wait, come] of late) {
      wait();
      extraGroups = [];
      await changed(3 + ++stand);
      await until(() => titles().length === 1);
      await sleep(200);
      press("Collapse All");
      await tick();
      document.querySelector<HTMLElement>(".grp")!.click();
      await tick();
      expect(expanded(), what).toEqual(["true"]);
      come();
      extraGroups = [["b.ttl", 4, 3]];
      await changed(3 + ++stand);
      await until(() => titles().length === 2);
      expect(expanded(), what).toEqual(["true", "false"]);
    }
  });

  it("all_groups_closed_ends_only_when_the_user_opens_the_last_one", async () => {
    await mountTool(true);
    const openFirst = async () => {
      press("Collapse All");
      await tick();
      document.querySelector<HTMLElement>(".grp")!.click();
      await tick();
    };
    await openFirst();
    checked = true;
    await changed(3 + ++stand);
    await sleep(200);
    expect(ws!.problemsUi.allCollapsed, "the check ended").toEqual({ file: ["/p/a.ttl"] });

    ws!.problemsUi.severities = ["Warning"];
    await tick();
    await openFirst();
    ws!.problemsUi.severities = [];
    await sleep(200);
    expect(ws!.problemsUi.allCollapsed, "the filter ended").toEqual({ file: ["/p/a.ttl"] });

    extraGroups = [["b.ttl", 4, 3]];
    await changed(3 + ++stand);
    await until(() => titles().length === 2);
    await openFirst();
    extraGroups = [];
    await changed(3 + ++stand);
    await until(() => titles().length === 1);
    await sleep(200);
    expect(ws!.problemsUi.allCollapsed, "the closed one is gone").toEqual({ file: ["/p/a.ttl"] });

    await openFirst();
    expect(ws!.problemsUi.allCollapsed).toEqual({});
    expect(expanded()).toEqual(["true"]);
  });

  it("all_groups_closed_is_one_state_with_those_opened_again", async () => {
    extraGroups = [["b.ttl", 4, 3]];
    await mountTool(false);
    await until(() => titles().length === 2);
    const open = () => [...document.querySelectorAll(".grp")].map((group) => group.getAttribute("aria-expanded"));
    const press = (title: string) => [...document.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.title.startsWith(title))!.click();
    press("Collapse All");
    await tick();
    expect(open()).toEqual(["false", "false"]);
    expect(ws!.problemsUi).toMatchObject({ collapsed: [], allCollapsed: { file: [] } });
    // One that comes later is closed as well.
    extraGroups = [["b.ttl", 4, 3], ["c.ttl", 5, 3]];
    stand = 2;
    await changed(5);
    await until(() => titles().length === 3);
    expect(open()).toEqual(["false", "false", "false"]);
    document.querySelectorAll<HTMLElement>(".grp")[1].click();
    await tick();
    expect(open()).toEqual(["false", "true", "false"]);
    expect(ws!.problemsUi.allCollapsed).toEqual({ file: ["/p/b.ttl"] });
    document.querySelectorAll<HTMLElement>(".grp")[1].click();
    await tick();
    expect(open()).toEqual(["false", "false", "false"]);
    // Another grouping has its own.
    ws!.problemGrouping = "severity";
    await until(() => titles()[0] === "Warnings");
    expect(open()).toEqual(["true"]);
    ws!.problemGrouping = "file";
    await until(() => titles().length === 3);
    expect(open()).toEqual(["false", "false", "false"]);
    press("Expand All");
    await tick();
    expect(open()).toEqual(["true", "true", "true"]);
    expect(ws!.problemsUi.allCollapsed).toEqual({});
    extraGroups = [];
  });

  it("a_pill_loads_only_the_problems_in_sight", async () => {
    await mountTool(false);
    const ids = Array.from({ length: 1000 }, (_, i) => `d${i + 10}`);
    ws!.showCountedProblems(ids, "Machine");
    await until(() => messages().includes("Problem 10"));
    expect(document.querySelector(".grp .cnts")?.textContent).toBe("1000");
    expect(looked).toEqual([ids.slice(0, 200)]);
    // A jump to one far below brings its page.
    ws!.pillFilter = { ids, title: "Machine" };
    ws!.problemGoal = { ids: ["d905"], root: "/p" };
    await until(() => selected() === "Problem 905");
    expect(new Set(looked.flat()).size).toBeLessThanOrEqual(600);
  });

  it("the_list_of_a_pill_stays_while_a_new_state_comes", async () => {
    await mountTool(false);
    ws!.showCountedProblems(["d3", "d1"], "Machine");
    await until(() => messages().length === 2);
    const seen = watched(() => messages().length);
    let answer!: () => void;
    lookupWaits = new Promise((resolve) => (answer = resolve));
    stand = 2;
    await changed(5);
    await sleep(250);
    expect(messages()).toEqual(["Problem 3", "Problem 1"]);
    answer();
    await sleep(20);
    expect(seen.filter((rows) => rows !== 2)).toEqual([]);
    // Another pill: nothing of the one before.
    lookupWaits = new Promise((resolve) => (answer = resolve));
    ws!.showCountedProblems(["d2"], "Asset");
    await tick();
    expect(messages()).toEqual([]);
    expect(document.querySelector(".empty")?.textContent?.trim()).toBe("");
    answer();
    await until(() => messages().join() === "Problem 2");
  });

  it("while_a_pill_filters_nothing_shows_a_filter_that_does_not_hold", async () => {
    await mountTool(false);
    ws!.problemsUi.severities = ["Warning"];
    ws!.problemsUi.foreground = true;
    ws!.setToolScope("problems", { mode: "Current", chosen: [] });
    pressAt(document.querySelector('[data-tool="problems"]'), { key: "f", ctrlKey: true });
    const field = () => document.querySelector<HTMLInputElement>('input[placeholder="Filter Problems"]');
    await until(() => field() !== null);
    field()!.value = "literal";
    field()!.dispatchEvent(new Event("input", { bubbles: true }));
    await until(() => asked.some((f) => f.text === "literal"));

    ws!.showCountedProblems(["d3", "d1"], "Machine");
    await until(() => messages().length === 2);
    expect(chips()).toEqual(["Machine"]);
    expect(document.querySelector(".fchip .fmain")?.getAttribute("title")).toBe("Only the Problems Counted in “Machine”");
    expect(field()?.value ?? "").toBe("");
    await until(() => (asked.at(-1)?.text ?? null) === null);
    const tabs = () => document.querySelector<HTMLButtonElement>('button[aria-label="Filter by the Foreground Tabs"]')!;
    expect(tabs().getAttribute("aria-pressed")).toBe("false");
    const eye = document.querySelector<HTMLButtonElement>('button[aria-label="Show in Problems"]')!;
    expect(eye.classList.contains("on")).toBe(false);
    eye.click();
    await tick();
    const severities = [...document.querySelectorAll<HTMLElement>(".menu-pop .mi")].filter((e) => ["Errors", "Warnings", "Weak Warnings", "Information"].includes(e.querySelector(".t")?.textContent ?? ""));
    expect(severities.map((e) => [e.getAttribute("aria-disabled"), e.getAttribute("aria-checked"), e.title])).toEqual(Array(4).fill(["true", "true", "Does Not Apply with the Filter “Machine”"]));
    eye.click();
    await tick();
    document.querySelector<HTMLButtonElement>('[aria-label="Problems Options"]')!.click();
    await tick();
    expect(document.querySelector(".menu-pop .mi")?.getAttribute("aria-disabled")).toBe("true");

    // Without it the others hold again, but for the search, whose text nobody sees any more.
    document.querySelector<HTMLButtonElement>('.fchip [aria-label="Show Everything"]')!.click();
    await until(() => chips().length === 3);
    expect(chips()).toEqual(["Severities", "Foreground Tabs", "Working Ontology"]);
    // The button for the tabs, which was not pressed, takes the place of the pill.
    ws!.showCountedProblems(["d3"], "Machine");
    await until(() => chips().join() === "Machine");
    tabs().click();
    await tick();
    expect(tabs().getAttribute("aria-pressed")).toBe("true");
    expect(chips()).toContain("Foreground Tabs");
  });

  it("a_pill_whose_problems_are_gone_says_so", async () => {
    await mountTool(false);
    gone = true;
    ws!.showCountedProblems(["d1"], "Machine");
    await until(() => document.querySelector(".empty")?.textContent?.trim() === "These Problems Are Gone");
  });

  it("the_filter_of_a_pill_ends_with_its_project", async () => {
    await mountTool(false);
    const project = ws!.project!;
    ws!.showCountedProblems(["d1"], "Machine");
    expect(ws!.pillFilter).not.toBeNull();
    expect(await ws!.close()).toBe(true);
    ws!.project = project;
    expect(ws!.pillFilter).toBeNull();
  });

  it("its_row_is_selected_once_and_a_closed_group_opens", async () => {
    spot = { type: "Listed", id: "d3", group: { type: "File", path: "/p/a.ttl", doc: 3 }, index: 2 };
    await mountTool(false);
    if (!ws) throw new Error("no workspace");
    ws.problemsUi.collapsed = ["/p/a.ttl"];
    ws.showProblems(["d3"]);
    await until(() => selected() === "Problem 3");
    expect(ws.problemsUi.collapsed).toEqual([]);
    // Once: what the user selects next stays, also as the list comes anew.
    document.querySelector<HTMLElement>(".pr")?.click();
    await emitCore("DiagnosticsChanged", { revision: 5, added: [], removed: [], changed: [], all: true });
    await sleep(250);
    expect(selected()).toBe("Problem 1");
  });

  it("the_window_opened_for_it_goes_there", async () => {
    spot = { type: "Listed", id: "d2", group: { type: "File", path: "/p/a.ttl", doc: 3 }, index: 1 };
    await mountTool(false, [], {}, diagnostic, (space) => space.showProblems(["d2"]));
    await until(() => selected() === "Problem 2");
  });

  it("in_the_foreground_filter_it_is_found_in_its_tab", async () => {
    await mountTool(false);
    if (!ws) throw new Error("no workspace");
    ws.openTab({ type: "entity", iri: "http://e/Machine" }, "Machine", "Class");
    ws.problemsUi.foreground = true;
    ws.showProblems(["d5"]);
    await until(() => selected() === "Problem 5");
    expect(ws.problemsUi.foreground).toBe(true);
  });

  it("filters_stay_and_what_they_hide_is_told", async () => {
    spot = { type: "Hidden", by: ["Severities", "Scope"] };
    await mountTool(false);
    if (!ws) throw new Error("no workspace");
    ws.problemsUi.severities = ["Error"];
    ws.showProblems(["d1"]);
    await until(() => note() !== null);
    expect(note()).toBe("Hidden by the filter: severities, ontologies");
    expect(ws.problemsUi.severities).toEqual(["Error"]);
    expect(selected()).toBeNull();
    // Another filter: what was said no longer holds.
    ws.problemsUi.severities = [];
    await until(() => note() === null);
  });

  it("the_ontologies_hide_nothing_from_the_views_in_the_foreground", async () => {
    await mountTool(false);
    if (!ws) throw new Error("no workspace");
    ws.openTab({ type: "entity", iri: "http://e/Machine" }, "Machine", "Class");
    ws.problemsUi.foreground = true;
    await until(() => document.querySelectorAll(".pr > .msg").length === 2);
    spot = { type: "Hidden", by: ["Severities", "Scope"] };
    ws.showProblems(["d1"]);
    await until(() => note() !== null);
    expect(note()).toBe("Hidden by the filter: severities");
    // Nothing else hides it: no tab in the foreground shows it.
    spot = { type: "Hidden", by: ["Scope"] };
    ws.showProblems(["d1"]);
    await until(() => note() === "Hidden by the filter: foreground tabs");
  });

  it("a_catalog_problem_outside_the_foreground_tabs_says_so_and_is_forgotten", async () => {
    // Its problems belong to the project, which is no group of a tab.
    spot = { type: "Listed", id: "d3", group: { type: "Project" }, index: 0 };
    await mountTool(false);
    if (!ws) throw new Error("no workspace");
    ws.openTab({ type: "file", path: "a.ttl" }, "a.ttl", "File");
    ws.problemsUi.foreground = true;
    await until(() => document.querySelectorAll(".pr > .msg").length === 3);
    ws.showProblems(["d3"]);
    await until(() => note() !== null);
    expect(note()).toBe("Hidden by the filter: foreground tabs");
    // What the user does next takes the note away.
    document.querySelector<HTMLElement>(".pr")?.click();
    await until(() => note() === null);
  });

  it("closing_a_group_by_key_ends_the_search_for_it", async () => {
    let answer: (value: unknown) => void = () => {};
    spot = new Promise((resolve) => (answer = resolve));
    await mountTool(false);
    if (!ws) throw new Error("no workspace");
    document.querySelector<HTMLElement>(".grp")?.click();
    document.querySelector<HTMLElement>(".grp")?.click();
    await until(() => document.querySelectorAll(".pr > .msg").length === 3);
    ws.showProblems(["d3"]);
    await until(() => spots > 0);
    pressAt(document.querySelector('[role="tree"]'), { key: "ArrowLeft" });
    await until(() => document.querySelector(".pr") === null);
    answer({ type: "Listed", id: "d3", group: { type: "File", path: "/p/a.ttl", doc: 3 }, index: 2 });
    await sleep(50);
    expect(document.querySelector(".pr")).toBeNull();
  });

  it("another_project_forgets_it", async () => {
    let answer: (value: unknown) => void = () => {};
    spot = new Promise((resolve) => (answer = resolve));
    await mountTool(false);
    if (!ws) throw new Error("no workspace");
    ws.showProblems(["d3"]);
    await until(() => spots > 0);
    ws.project = { revision: 4, root: "/other", documents: [], current: 3, name: "o", has_settings: true };
    answer({ type: "Listed", id: "d3", group: { type: "File", path: "/p/a.ttl", doc: 3 }, index: 2 });
    await sleep(50);
    expect(selected()).toBeNull();
  });
});

describe("keys of the tree", () => {
  const press = (list: HTMLElement, key: string, shiftKey = false) => list.dispatchEvent(new KeyboardEvent("keydown", { key, shiftKey, bubbles: true }));
  const chosen = () => document.querySelector(".tree .sel")?.textContent?.trim() ?? null;

  it("the_keys_go_through_groups_and_problems_as_in_every_tree", async () => {
    await mountTool(false);
    await until(() => document.querySelectorAll(".pr > .msg").length === 3);
    const list = document.querySelector<HTMLElement>('[data-tool="problems"] [role="tree"]')!;
    press(list, "Home");
    await tick();
    expect(chosen()).toContain("a.ttl");
    press(list, "ArrowDown");
    await tick();
    expect(chosen()).toContain("Problem 1");
    press(list, "End");
    await tick();
    expect(chosen()).toContain("Problem 3");
    // ← on a problem selects its group, ← on the open group closes it.
    press(list, "ArrowLeft");
    await tick();
    expect(chosen()).toContain("a.ttl");
    press(list, "ArrowLeft");
    await until(() => document.querySelectorAll(".pr > .msg").length === 0);
    press(list, "ArrowRight");
    await until(() => document.querySelectorAll(".pr > .msg").length === 3);
  });

  it("shift_f10_opens_the_menu_of_the_selected_problem", async () => {
    await mountTool(false);
    await until(() => document.querySelectorAll(".pr > .msg").length === 3);
    const list = document.querySelector<HTMLElement>('[data-tool="problems"] [role="tree"]')!;
    press(list, "Home");
    press(list, "ArrowDown");
    await tick();
    press(list, "F10", true);
    await until(() => document.querySelector('.menu-pop[aria-label="Problem"]') !== null);
  });

  /** Selects the problem `n` of a.ttl with the keys. */
  async function selectProblem(list: HTMLElement, n: number) {
    press(list, "Home");
    for (let i = 0; i < n; i++) press(list, "ArrowDown");
    await tick();
    expect(document.querySelector('[data-tool="problems"] .sel')?.textContent).toContain(`Problem ${n}`);
  }

  it("alt_enter_without_a_selected_problem_leaves_the_key", async () => {
    await mountTool(false);
    await until(() => document.querySelectorAll(".pr > .msg").length === 3);
    const list = document.querySelector<HTMLElement>('[data-tool="problems"] [role="tree"]')!;
    list.focus();
    expect(quickFixes.enabled?.(null)).toEqual(msg("problems-none-selected"));
    expect(pressAt(list, { key: "Enter", altKey: true }).defaultPrevented).toBe(false);
    await tick();
    expect(document.querySelector(".menu-pop")).toBeNull();
  });

  it("alt_enter_shows_the_menu_of_the_selected_problem_with_its_fixes", async () => {
    await mountTool(false);
    await until(() => document.querySelectorAll(".pr > .msg").length === 3);
    const list = document.querySelector<HTMLElement>('[data-tool="problems"] [role="tree"]')!;
    await selectProblem(list, 1);
    expect(pressAt(list, { key: "Enter", altKey: true }).defaultPrevented).toBe(true);
    await until(() => document.querySelector('.menu-pop[aria-label="Problem"]') !== null);
    expect(document.querySelector('.menu-pop[aria-label="Problem"]')?.textContent).toContain("Fix It");
  });

  it("the_bulb_of_the_selected_problem_opens_its_menu", async () => {
    await mountTool(false);
    await until(() => document.querySelectorAll(".pr > .msg").length === 3);
    const list = document.querySelector<HTMLElement>('[data-tool="problems"] [role="tree"]')!;
    expect(document.querySelector(".fix-bulb")).toBeNull();
    await selectProblem(list, 1);
    const bulb = document.querySelector<HTMLElement>(".sel .fix-bulb")!;
    expect(bulb.title).toBe("Show Quick Fixes (Alt+Enter)");
    bulb.click();
    await until(() => document.querySelector('.menu-pop[aria-label="Problem"]') !== null);
    expect(document.querySelector('.menu-pop[aria-label="Problem"]')?.textContent).toContain("Fix It");
  });

  it("a_row_without_a_fix_has_no_bulb", async () => {
    await mountTool(false);
    await until(() => document.querySelectorAll(".pr > .msg").length === 3);
    await selectProblem(document.querySelector<HTMLElement>('[data-tool="problems"] [role="tree"]')!, 2);
    expect(document.querySelector(".fix-bulb")).toBeNull();
  });

  it("escape_leaves_the_rule_menu_step_by_step", async () => {
    await mountTool(false);
    await until(() => document.querySelectorAll(".pr > .msg").length === 3);
    const list = document.querySelector<HTMLElement>('[data-tool="problems"] [role="tree"]')!;
    await selectProblem(list, 1);
    pressAt(list, { key: "Enter", altKey: true });
    const at = () => document.activeElement as HTMLElement;
    await until(() => at().textContent === "Fix It");
    // Past the fix, and past Go to Source where that is on.
    for (let i = 0; i < 3 && at().dataset.action !== "problem.configureRule"; i++) pressAt(at(), { key: "ArrowDown", bubbles: true });
    expect(at().dataset.action).toBe("problem.configureRule");
    pressAt(at(), { key: "ArrowRight", bubbles: true });
    await until(() => at().dataset.action === "problem.suppressHere" || at().dataset.action === "problem.suppressInFile");
    pressAt(at(), { key: "Escape", bubbles: true });
    await until(() => at().dataset.action === "problem.configureRule");
    expect(document.querySelectorAll(".menu-pop")).toHaveLength(1);
    pressAt(at(), { key: "Escape", bubbles: true });
    await until(() => document.querySelector(".menu-pop") === null);
  });

  it("several_fixes_are_shown_before_one_is_applied", async () => {
    const calls: string[] = [];
    await mountTool(false, calls, {}, (n) => {
      const d = diagnostic(n);
      if (d.fixes.length) d.fixes.push({ ...d.fixes[0], title: foreign("Another Fix"), key: "another" });
      return d;
    });
    await until(() => document.querySelectorAll(".pr > .msg").length === 3);
    const list = document.querySelector<HTMLElement>('[data-tool="problems"] [role="tree"]')!;
    await selectProblem(list, 1);
    pressAt(list, { key: "Enter", altKey: true, shiftKey: true });
    await until(() => document.querySelector(".menu-pop") !== null || calls.includes("preview_quick_fix"));
    expect(document.querySelector(".menu-pop")?.textContent).toContain("Another Fix");
    expect(calls).not.toContain("apply_quick_fix");
  });

  it("alt_enter_on_a_problem_without_fixes_says_so_in_its_menu", async () => {
    await mountTool(false);
    await until(() => document.querySelectorAll(".pr > .msg").length === 3);
    const list = document.querySelector<HTMLElement>('[data-tool="problems"] [role="tree"]')!;
    await selectProblem(list, 2);
    expect(pressAt(list, { key: "Enter", altKey: true }).defaultPrevented).toBe(true);
    await until(() => document.querySelector('.menu-pop[aria-label="Problem"]') !== null);
    const menu = document.querySelector('.menu-pop[aria-label="Problem"]')?.textContent ?? "";
    expect(menu).toContain("No Quick Fixes");
    expect(menu).toContain("Configure Rule");
  });

  it("alt_shift_enter_on_a_problem_without_fixes_says_so", async () => {
    await mountTool(false);
    await until(() => document.querySelectorAll(".pr > .msg").length === 3);
    const list = document.querySelector<HTMLElement>('[data-tool="problems"] [role="tree"]')!;
    await selectProblem(list, 2);
    expect(pressAt(list, { key: "Enter", altKey: true, shiftKey: true }).defaultPrevented).toBe(true);
    await until(() => noticeText(ws) === "No Quick Fixes");
  });
});

describe("keys between the filter and the list", () => {
  it("arrow_down_and_escape_in_the_filter_go_to_the_problems", async () => {
    await mountTool(false);
    const list = document.querySelector<HTMLElement>('[data-tool="problems"] [role="tree"]');
    if (!list) throw new Error("no list");
    pressAt(list, { key: "f", code: "KeyF", ctrlKey: true, bubbles: true });
    await until(() => document.activeElement?.tagName === "INPUT");
    const input = document.activeElement as HTMLInputElement;
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true }));
    expect(document.activeElement).toBe(list);
    input.focus();
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    await tick();
    expect(document.activeElement).toBe(list);
  });
});

describe("pages of the problems as the content changes", () => {
  function deferred<T>() {
    let resolve!: (value: T) => void;
    const promise = new Promise<T>((done) => (resolve = done));
    return { promise, resolve };
  }

  /** A project with one file and one problem in it; `core` says what the core answers now. */
  function mountPages(core: {
    revision: number;
    text: string | null;
    page: (filterText: string | null, offset: number) => unknown;
    total?: number;
    byId?: (ids: string[]) => unknown;
    positioned?: boolean;
    stand?: number;
    summaries?: number;
    fails?: boolean;
    spot?: unknown;
    calls?: string[];
  }) {
    mockIPC(
      (cmd, args) => {
        core.calls?.push(cmd);
        const a = args as { filter: { text: string | null } };
        if (cmd === "problem_summary") {
          core.summaries = (core.summaries ?? 0) + 1;
          if (core.fails) throw new Error("no answer");
          return {
            revision: core.revision,
            stand: core.stand,
            partial: false,
            positioned: core.positioned ?? true,
            failed: null,
            groups: [{ key: { type: "File", path: "/p/a.ttl", doc: 3 }, title: "a.ttl", counts: { error: 0, warning: core.total ?? 1, weak_warning: 0, info: 0 } }],
          };
        }
        if (cmd === "problem_page") return core.page(a.filter.text ?? null, (args as { offset: number }).offset);
        if (cmd === "problem_spot") return core.spot;
        if (cmd === "diagnostics_by_id") return core.byId?.((args as { ids: string[] }).ids) ?? [];
        if (cmd === "read_file") return { path: (args as { path: string }).path, text: "", hash: "h" };
        // As the core: no document at the place, a text tab by the path in the project.
        if (cmd === "file_target") return { type: "Text", path: (args as { path: string }).path.replace(/^\/p\//, "") };
        return null;
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    ws = new Workspace();
    ws.openTool = () => {};
    ws.listen();
    ws.project = { revision: 4, root: "/p", documents: [], current: 3, name: "p", has_settings: true };
    mountTest(ProblemsTool, { target: document.body, props: { ws, layout: new ToolLayout() } });
    windowKeys(ws);
  }

  const shown = () => [...document.querySelectorAll('[data-tool="problems"] .pr > .msg')].map((m) => m.textContent);
  const at = (file: string) => ({ ...place(file, 1), doc: null });
  const problem = (id: string, text: string, file = "/p/a.ttl"): Diagnostic => ({ ...diagnostic(1), id, message: foreign(text), locations: [at(file)] });

  async function searchFor(text: string): Promise<void> {
    pressAt(document.querySelector<HTMLElement>('[data-tool="problems"] [role="tree"]'), { key: "f", code: "KeyF", ctrlKey: true, bubbles: true });
    await until(() => document.querySelector('[data-tool="problems"] input') !== null);
    const input = document.querySelector<HTMLInputElement>('[data-tool="problems"] input');
    if (!input) throw new Error("no field");
    input.value = text;
    input.dispatchEvent(new Event("input", { bubbles: true }));
  }

  it("other_names_ask_again_only_while_something_is_searched", async () => {
    await mountTool(false);
    await new Promise((r) => setTimeout(r, 300));
    const before = asked.length;
    await emitCore("NamesChanged", { revision: 4 });
    await emitCore("EntityIndexReady", { revision: 4 });
    await new Promise((r) => setTimeout(r, 300));
    expect(asked).toHaveLength(before);
    await searchFor("machine");
    await until(() => asked.at(-1)?.text === "machine");
    for (const event of ["NamesChanged", "EntityIndexReady"] as const) {
      const now = asked.length;
      await emitCore(event, { revision: 4 });
      await until(() => asked.length > now);
      expect(asked.at(-1)?.text).toBe("machine");
    }
  });

  it("a_row_found_by_the_short_form_of_its_entity_shows_it_while_that_is_searched", async () => {
    const iri = "https://e.org/mfg#controls";
    names = { [iri]: ["steuert", "mfg:controls"] };
    const named = { ...diagnostic(1), message: msg("foreign", { text: { type: "Entity", value: iri } }) };
    await mountTool(false, [], {}, (n) => (n === 1 ? named : diagnostic(n)));
    await until(() => shown().includes("steuert"));
    await searchFor("control");
    await until(() => shown().includes("steuert mfg:controls"));
    expect(document.querySelector('[data-tool="problems"] .pr .by mark')?.textContent).toBe("control");
    await searchFor("steuer");
    await until(() => document.querySelector('[data-tool="problems"] .pr mark')?.textContent === "steuer");
    expect(shown()).toContain("steuert");
    expect(document.querySelector('[data-tool="problems"] .by')).toBeNull();
  });

  it("another_language_asks_again_only_while_something_is_searched", async () => {
    uiSettings.current = uiSettingsOf({ language: "English" });
    const core = { revision: 4, text: null, summaries: 0, page: () => ({ revision: 4, total: 1, items: [problem("d1", "a problem")] }) };
    mountPages(core);
    await until(() => shown().includes("a problem"));
    const before = core.summaries;
    uiSettings.current = uiSettingsOf({ language: "German" });
    await tick();
    expect(core.summaries).toBe(before);
    expect(shown()).toEqual(["a problem"]);
    await searchFor("a");
    await until(() => core.summaries === before + 1);
    uiSettings.current = uiSettingsOf({ language: "English" });
    await until(() => core.summaries === before + 2);
  });

  it("another_search_with_the_same_counts_shows_its_own_problems", async () => {
    const later = deferred<unknown>();
    let asked = false;
    mountPages({
      revision: 4,
      text: null,
      page: (text) => {
        if (text !== "new") return { revision: 4, total: 1, items: [problem("d1", "old problem")] };
        asked = true;
        return later.promise;
      },
    });
    await until(() => shown().includes("old problem"));
    const tool = document.querySelector<HTMLElement>('[data-tool="problems"] [role="tree"]');
    pressAt(tool, { key: "f", code: "KeyF", ctrlKey: true, bubbles: true });
    await until(() => document.querySelector('[data-tool="problems"] input') !== null);
    const input = document.querySelector<HTMLInputElement>('[data-tool="problems"] input');
    if (!input) throw new Error("no field");
    input.value = "new";
    input.dispatchEvent(new Event("input", { bubbles: true }));
    await until(() => asked);
    await tick();
    // The rows stay until those of the new search can take their place; no placeholders in between.
    expect(shown()).toEqual(["old problem"]);
    expect(document.querySelector('[data-tool="problems"] .pr[aria-busy]')).toBeNull();
    later.resolve({ revision: 4, total: 1, items: [problem("d2", "new problem")] });
    await until(() => shown().includes("new problem"));
    expect(shown()).toEqual(["new problem"]);
  });

  it("a_new_revision_keeps_the_rows_until_its_page_comes", async () => {
    const later = deferred<unknown>();
    const core = { revision: 4, text: null, page: (_: string | null): unknown => ({ revision: 4, total: 1, items: [problem("d1", "before")] }) };
    mountPages(core);
    await until(() => shown().includes("before"));
    core.revision = 5;
    core.page = () => later.promise;
    await emitCore("DiagnosticsChanged", { revision: 5, added: [], removed: [], changed: [], all: true });
    await new Promise((r) => setTimeout(r, 300));
    expect(shown()).toEqual(["before"]);
    later.resolve({ revision: 5, total: 1, items: [problem("d1", "after")] });
    await until(() => shown().includes("after"));
  });

  it("a_problem_that_moves_over_the_border_of_two_pages_shows_once", async () => {
    const later = deferred<void>();
    // The problems by their numbers; the first one is fixed later.
    let all = Array.from({ length: 205 }, (_, i) => i);
    const core = {
      revision: 4,
      text: null,
      total: 205,
      page: (_: string | null, offset: number): unknown => ({ revision: core.revision, total: all.length, items: all.slice(offset, offset + 200).map((n) => problem(`d${n}`, `p${n}`)) }),
    };
    mountPages(core);
    await until(() => shown().length > 0);
    pressAt(document.querySelector<HTMLElement>('[data-tool="problems"] [role="tree"]'), { key: "End" });
    await until(() => shown().includes("p199") && shown().includes("p200"));
    const before = shown();
    const counted = () => document.querySelector('[data-tool="problems"] .pr')?.getAttribute("aria-setsize");
    all = all.slice(1);
    core.revision = 5;
    core.total = 204;
    const page = core.page;
    core.page = (text, offset) => (offset === 0 ? page(text, 0) : later.promise.then(() => page(text, offset)));
    await emitCore("DiagnosticsChanged", { revision: 5, added: [], removed: [], changed: [], all: true });
    // The first page is there, the second is not: nothing changes until both can show.
    await new Promise((r) => setTimeout(r, 300));
    expect(shown()).toEqual(before);
    later.resolve();
    await until(() => counted() === "204");
    expect(shown().at(-1)).toBe("p204");
    expect(document.querySelector('[data-tool="problems"] .pr[aria-busy]')).toBeNull();
    expect(new Set(shown()).size).toBe(shown().length);
  });

  it("rows_that_read_alike_show_their_lines", async () => {
    const anchor = { type: "Entity" as const, doc: 3, iri: "http://e/A" };
    const on = (id: string, text: string, line: number): Diagnostic => ({ ...problem(id, text), locations: [{ ...place("/p/a.ttl", line), anchor }] });
    mountPages({ revision: 4, text: null, total: 3, page: () => ({ revision: 4, total: 3, items: [on("d1", "same", 176), on("d2", "same", 182), on("d3", "other", 190)] }) });
    await until(() => shown().length === 3);
    const lines = [...document.querySelectorAll('[data-tool="problems"] .pr .where')].map((w) => w.textContent?.match(/:\d+$/)?.[0] ?? "");
    expect(lines).toEqual([":176", ":182", ""]);
  });

  it("a_problem_alone_again_loses_its_line", async () => {
    const anchor = { type: "Entity" as const, doc: 3, iri: "http://e/A" };
    // The last one, on the second page, reads like the first.
    const all = Array.from({ length: 201 }, (_, i): Diagnostic => ({ ...problem(`d${i}`, i === 200 ? "p0" : `p${i}`), locations: [{ ...place("/p/a.ttl", i + 1), anchor }] }));
    const core = { revision: 4, text: null, total: 201, page: (_: string | null, offset: number): unknown => ({ revision: core.revision, total: core.total, items: all.slice(offset, offset + 200) }) };
    mountPages(core);
    await until(() => shown().includes("p0"));
    const tree = document.querySelector<HTMLElement>('[data-tool="problems"] [role="tree"]');
    pressAt(tree, { key: "End" });
    await until(() => shown().includes("p199") && shown().at(-1) === "p0");
    pressAt(tree, { key: "Home" });
    const first = () => document.querySelector('[data-tool="problems"] .pr .where')?.textContent ?? "";
    await until(() => shown()[0] === "p0" && first().endsWith(":1"));
    all.pop();
    core.revision = 5;
    core.total = 200;
    await emitCore("DiagnosticsChanged", { revision: 5, added: [], removed: ["d200"], changed: [], all: false });
    await until(() => document.querySelector('[data-tool="problems"] .grp .cnts')?.textContent?.trim() === "200");
    expect(first()).not.toContain(":1");
  });

  it("a_problem_asked_for_is_selected_by_its_id_while_its_page_is_of_an_older_check", async () => {
    const old = [problem("d1", "first"), problem("d2", "second")];
    const fresh = [problem("d0", "new"), ...old];
    const later = deferred<unknown>();
    const core = { revision: 4, text: null, total: 2, stand: 1, page: (): unknown => ({ revision: 4, stand: 1, total: 2, items: old }), spot: { revision: 5, stand: 2, spot: { type: "Listed", id: "d1", group: { type: "File", path: "/p/a.ttl", doc: 3 }, index: 1 } } };
    mountPages(core);
    await until(() => shown().length === 2);
    // The new lists are known, their page fails at first: the old rows stay.
    Object.assign(core, { revision: 5, total: 3, stand: 2 });
    let pages = 0;
    core.page = () => (++pages === 1 ? Promise.reject(new Error("not now")) : later.promise);
    await emitCore("DiagnosticsChanged", { revision: 5, added: [], removed: [], changed: [], all: true });
    await until(() => pages >= 2);
    ws!.showProblems(["d1"]);
    await sleep(50);
    expect(document.querySelector(".pr.sel > .msg")?.textContent ?? null).not.toBe("second");
    later.resolve({ revision: 5, stand: 2, total: 3, items: fresh });
    await until(() => shown().length === 3);
    await until(() => document.querySelector(".pr.sel > .msg")?.textContent === "first");
  });

  it("a_fixed_problem_leaves_the_others_until_the_new_page_comes", async () => {
    const later = deferred<unknown>();
    const items = ["d1", "d2", "d3"].map((id) => problem(id, id));
    const core = { revision: 4, text: null, total: 3, page: (): unknown => ({ revision: 4, total: 3, items }) };
    mountPages(core);
    await until(() => shown().length === 3);
    [...document.querySelectorAll<HTMLElement>('[data-tool="problems"] .pr')][2].click();
    core.revision = 5;
    core.total = 2;
    let asked = false;
    core.page = () => {
      asked = true;
      return later.promise;
    };
    await emitCore("DiagnosticsChanged", { revision: 5, added: [], removed: ["d1"], changed: [], all: false });
    await until(() => asked);
    await tick();
    expect(shown()).toEqual(["d1", "d2", "d3"]);
    later.resolve({ revision: 5, total: 2, items: items.slice(1) });
    await until(() => shown().length === 2);
    expect(shown()).toEqual(["d2", "d3"]);
    expect(document.querySelector('[data-tool="problems"] [aria-selected="true"] .msg')?.textContent).toBe("d3");
  });

  it("changes_during_a_slow_page_show_after_it_without_starting_over", async () => {
    const first = deferred<unknown>();
    const core = { revision: 4, text: null, page: (): unknown => ({ revision: 4, total: 1, items: [problem("d1", "r4")] }) };
    mountPages(core);
    await until(() => shown().includes("r4"));
    core.revision = 5;
    let asked = false;
    core.page = () => {
      asked = true;
      return first.promise;
    };
    await emitCore("DiagnosticsChanged", { revision: 5, added: [], removed: [], changed: [], all: true });
    await until(() => asked);
    core.revision = 6;
    core.page = () => ({ revision: 6, total: 1, items: [problem("d1", "r6")] });
    await emitCore("DiagnosticsChanged", { revision: 6, added: [], removed: [], changed: [], all: true });
    first.resolve({ revision: 5, total: 1, items: [problem("d1", "r5")] });
    await until(() => shown().includes("r6"));
  });

  it("a_closed_group_takes_a_new_filter_without_asking_for_pages", async () => {
    let pages = 0;
    const core = { revision: 4, text: null, total: 1, page: (): unknown => (pages++, { revision: 4, total: 1, items: [problem("d1", "one")] }) };
    mountPages(core);
    await until(() => shown().includes("one"));
    document.querySelector<HTMLElement>('[data-tool="problems"] .grp')?.click();
    await until(() => shown().length === 0);
    const before = pages;
    core.total = 7;
    ws!.problemsUi.severities = ["Warning"];
    await until(() => document.querySelector('[data-tool="problems"] .grp .cnts')?.textContent?.trim() === "7");
    expect(pages).toBe(before);
  });

  /** Two pages of problems; `wait` holds back the answers under a filter by severity. */
  async function mountTwoPages(wait: Promise<void> | null) {
    const all = Array.from({ length: 205 }, (_, i) => problem(`d${i}`, `p${i}`));
    let filtered = 0;
    const core: Parameters<typeof mountPages>[0] = {
      revision: 4,
      text: null,
      total: 205,
      page: (_, offset) => {
        const answer = { revision: 4, total: 205, items: all.slice(offset, offset + 200) };
        if (ws!.problemsUi.severities.length === 0) return answer;
        filtered++;
        return wait ? wait.then(() => answer) : answer;
      },
    };
    mountPages(core);
    await until(() => shown().includes("p0"));
    const tree = document.querySelector<HTMLElement>('[data-tool="problems"] [role="tree"]');
    return { core, press: (key: string) => pressAt(tree, { key }), filtered: () => filtered };
  }

  it("a_page_seen_before_a_filter_loads_again_after_it", async () => {
    const { press, filtered } = await mountTwoPages(null);
    press("End");
    await until(() => shown().includes("p204"));
    press("Home");
    await until(() => shown().includes("p0"));
    ws!.problemsUi.severities = ["Warning"];
    await until(() => filtered() > 0);
    await new Promise((r) => setTimeout(r, 50));
    ws!.problemsUi.severities = [];
    await new Promise((r) => setTimeout(r, 50));
    press("End");
    await until(() => shown().includes("p204"));
  });

  it("rows_scrolled_to_during_a_filter_taken_back_load", async () => {
    const { press, filtered } = await mountTwoPages(new Promise(() => {}));
    ws!.problemsUi.severities = ["Warning"];
    await until(() => filtered() > 0);
    press("End");
    await new Promise((r) => setTimeout(r, 50));
    ws!.problemsUi.severities = [];
    await until(() => shown().includes("p204"));
  });

  it("rows_scrolled_to_load_also_when_the_first_answer_after_the_filter_fails", async () => {
    const { core, press, filtered } = await mountTwoPages(new Promise(() => {}));
    ws!.problemsUi.severities = ["Warning"];
    await until(() => filtered() > 0);
    press("End");
    await new Promise((r) => setTimeout(r, 50));
    core.fails = true;
    const before = core.summaries ?? 0;
    ws!.problemsUi.severities = [];
    await until(() => (core.summaries ?? 0) > before);
    core.fails = false;
    await emitCore("DiagnosticsChanged", { revision: 4, added: [], removed: [], changed: [], all: true });
    await until(() => shown().includes("p204"));
  });

  it("the_keys_go_on_from_a_row_selected_while_it_loaded", async () => {
    const later = deferred<void>();
    const all = Array.from({ length: 205 }, (_, i) => problem(`d${i}`, `p${i}`));
    const page = (offset: number) => ({ revision: 4, total: 205, items: all.slice(offset, offset + 200) });
    mountPages({ revision: 4, text: null, total: 205, page: (_, offset) => (offset === 0 ? page(0) : later.promise.then(() => page(offset))) });
    await until(() => shown().length > 0);
    const tree = document.querySelector<HTMLElement>('[data-tool="problems"] [role="tree"]');
    pressAt(tree, { key: "End" });
    await until(() => shown().includes("p199"));
    later.resolve();
    await until(() => shown().includes("p204"));
    const selected = () => document.querySelector('[data-tool="problems"] [aria-selected="true"] .msg')?.textContent;
    await until(() => selected() === "p204");
    pressAt(tree, { key: "ArrowUp" });
    await until(() => selected() === "p203");
  });

  it("an_old_problem_lookup_does_not_replace_a_newer_destination", async () => {
    const waiting = deferred<Diagnostic[]>();
    const page = deferred<unknown>();
    let looking = false;
    let loading = false;
    const d = problem("d1", "the problem");
    const core = {
      revision: 4,
      text: null,
      page: (): unknown => ({ revision: 4, total: 1, items: [d] }),
      byId: () => { looking = true; return waiting.promise; },
    };
    mountPages(core);
    await until(() => shown().includes("the problem"));
    core.revision = 5;
    core.page = () => { loading = true; return page.promise; };
    await emitCore("DiagnosticsChanged", { revision: 5, added: [], removed: [], changed: [], all: true });
    await until(() => loading);
    document.querySelector(".pr > .msg")!.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
    await until(() => looking);
    ws!.openTab({ type: "ontology", doc: 3 });
    waiting.resolve([d]);
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(ws!.tab(ws!.active)?.target).toEqual({ type: "ontology", doc: 3 });
  });

  it("a_fix_asked_for_before_a_new_page_came_shows_at_its_row", async () => {
    const page = deferred<unknown>();
    const waiting = deferred<Diagnostic[]>();
    const all = Array.from({ length: 40 }, (_, i) => problem(`d${i}`, `p${i}`));
    const two = { ...all[39], fixes: [...all[39].fixes, { ...all[39].fixes[0], title: foreign("Another Fix"), key: "another" }] };
    let looking = false;
    const core = { revision: 4, text: null, total: 40, page: (): unknown => ({ revision: 4, total: 40, items: all }), byId: () => ((looking = true), waiting.promise) };
    mountPages(core);
    await until(() => shown().length > 0);
    const list = document.querySelector<HTMLElement>('[data-tool="problems"] [role="tree"]')!;
    pressAt(list, { key: "End" });
    await until(() => shown().includes("p39"));
    core.revision = 5;
    core.page = () => page.promise;
    await emitCore("DiagnosticsChanged", { revision: 5, added: [], removed: [], changed: [], all: true });
    await new Promise((r) => setTimeout(r, 300));
    pressAt(list, { key: "Enter", altKey: true, shiftKey: true });
    await until(() => looking);
    page.resolve({ revision: 5, total: 40, items: all.map((d) => ({ ...d })) });
    await new Promise((r) => setTimeout(r, 50));
    list.scrollTop = 0;
    waiting.resolve([two]);
    await until(() => document.querySelector(".menu-pop") !== null);
    expect(list.scrollTop).toBeGreaterThan(0);
  });

  it("a_menu_that_comes_late_does_not_open_for_another_row", async () => {
    const found = deferred<unknown>();
    const core = {
      revision: 4,
      text: null,
      page: (_: string | null): unknown => ({ revision: 4, total: 2, items: [problem("d1", "first"), problem("d2", "second")] }),
      byId: () => found.promise,
      total: 2,
    };
    mountPages(core);
    await until(() => shown().length === 2);
    // The rows wait for their next check: the menu looks the problem up first.
    core.revision = 5;
    core.page = () => new Promise(() => {});
    await emitCore("DiagnosticsChanged", { revision: 5, added: [], removed: [], changed: [], all: true });
    await new Promise((r) => setTimeout(r, 300));
    const [first, second] = document.querySelectorAll<HTMLElement>('[data-tool="problems"] .pr');
    first.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
    second.click();
    found.resolve([problem("d1", "first")]);
    await new Promise((r) => setTimeout(r, 20));
    expect(document.querySelector(".menu-pop")).toBeNull();
    expect(second.classList.contains("sel")).toBe(true);
  });

  it.each(["another problem was asked for", "a click elsewhere"])("a_menu_on_its_way_does_not_open_after: %s", async (way) => {
    const found = deferred<unknown>();
    const items = [problem("d1", "first"), problem("d2", "second")];
    const later = deferred<unknown>();
    const core = {
      revision: 4,
      text: null,
      page: (_: string | null): unknown => ({ revision: 4, stand: 1, total: 2, items }),
      byId: () => found.promise,
      total: 2,
      stand: 1,
      spot: { revision: 5, stand: 1, spot: { type: "Listed", id: "d2", group: { type: "File", path: "/p/a.ttl", doc: 3 }, index: 1 } },
    };
    mountPages(core);
    await until(() => shown().length === 2);
    core.revision = 5;
    core.page = () => later.promise;
    await emitCore("DiagnosticsChanged", { revision: 5, added: [], removed: [], changed: [], all: true });
    await sleep(300);
    const row = (n: number) => document.querySelectorAll<HTMLElement>('[data-tool="problems"] .pr')[n];
    row(0).dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
    if (way.includes("click")) document.body.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
    else {
      ws!.showProblems(["d2"]);
      await until(() => row(1).classList.contains("sel"));
    }
    found.resolve([problem("d1", "first")]);
    await sleep(20);
    expect(document.querySelector(".menu-pop")).toBeNull();
  });

  it("the_first_fix_on_its_way_does_nothing_after_a_click_elsewhere", async () => {
    const calls: string[] = [];
    const found = deferred<unknown>();
    const later = deferred<unknown>();
    const fix = { title: foreign("Remove"), kind: { type: "Change", components: 1 }, key: "k", name: "n" };
    const core = {
      revision: 4,
      text: null,
      page: (_: string | null): unknown => ({ revision: 4, stand: 1, total: 1, items: [problem("d1", "first")] }),
      byId: () => found.promise,
      total: 1,
      stand: 1,
      calls,
    };
    mountPages(core);
    await until(() => shown().length === 1);
    core.revision = 5;
    core.page = () => later.promise;
    await emitCore("DiagnosticsChanged", { revision: 5, added: [], removed: [], changed: [], all: true });
    await sleep(300);
    document.querySelector<HTMLElement>('[data-tool="problems"] .pr')!.click();
    pressAt(document.querySelector<HTMLElement>('[data-tool="problems"] [role="tree"]')!, { key: "Enter", altKey: true, shiftKey: true });
    await sleep(20);
    document.body.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
    found.resolve([{ ...problem("d1", "first"), fixes: [fix] }]);
    await sleep(20);
    expect(calls).toContain("diagnostics_by_id");
    expect(calls).not.toContain("preview_quick_fix");
  });

  it("alt_enter_on_a_stale_row_shows_its_problem_as_it_is_now", async () => {
    const later = deferred<unknown>();
    // Before the new check the problem had no fix; now it has one.
    const core = {
      revision: 4,
      text: null,
      page: (_: string | null): unknown => ({ revision: 4, total: 1, items: [{ ...problem("d1", "the problem"), fixes: [] }] }),
      byId: () => [problem("d1", "the problem")],
    };
    mountPages(core);
    await until(() => shown().includes("the problem"));
    core.revision = 5;
    core.page = () => later.promise;
    await emitCore("DiagnosticsChanged", { revision: 5, added: [], removed: [], changed: [], all: true });
    await new Promise((r) => setTimeout(r, 300));
    const list = document.querySelector<HTMLElement>('[data-tool="problems"] [role="tree"]')!;
    pressAt(list, { key: "Home" });
    pressAt(list, { key: "ArrowDown" });
    await tick();
    expect(pressAt(list, { key: "Enter", altKey: true }).defaultPrevented).toBe(true);
    await until(() => document.querySelector('.menu-pop[aria-label="Problem"]') !== null);
    expect(document.querySelector('.menu-pop[aria-label="Problem"]')?.textContent).toContain("Fix It");
  });

  it("pages_come_again_when_the_check_places_its_problems_at_the_same_revision", async () => {
    const core = {
      revision: 4,
      text: null,
      positioned: false,
      page: (_: string | null): unknown => ({ revision: 4, total: 1, items: [problem("d1", core.positioned ? "placed" : "not placed yet")] }),
    };
    mountPages(core);
    await until(() => shown().includes("not placed yet"));
    core.positioned = true;
    await emitCore("DiagnosticsChanged", { revision: 4, added: [], removed: [], changed: [], all: true });
    await until(() => shown().includes("placed"));
  });

  it("a_page_of_other_lists_than_the_summary_is_not_joined_and_the_summary_is_asked_again", async () => {
    const core = {
      revision: 4,
      text: null,
      stand: 1,
      summaries: 0,
      page: (_: string | null): unknown => ({ revision: 4, total: 1, stand: 2, items: [problem("d1", "from the newer lists")] }),
    };
    mountPages(core);
    await until(() => core.summaries > 1);
    await new Promise((r) => setTimeout(r, 100));
    expect(shown()).not.toContain("from the newer lists");
    core.stand = 2;
    await emitCore("DiagnosticsChanged", { revision: 4, added: [], removed: [], changed: [], all: true });
    await until(() => shown().includes("from the newer lists"));
  });

  it("opening_a_row_whose_page_comes_again_opens_the_problem_as_it_is_now", async () => {
    const later = deferred<unknown>();
    const core = {
      revision: 4,
      text: null,
      page: (_: string | null): unknown => ({ revision: 4, total: 1, items: [problem("d1", "same", "/p/a.ttl")] }),
      byId: (_: string[]): unknown => [],
    };
    mountPages(core);
    await until(() => shown().includes("same"));
    core.revision = 5;
    core.page = () => later.promise;
    // The same problem moved to b.ttl meanwhile: it opens there, before its page came.
    core.byId = (ids) => (ids.includes("d1") ? [problem("d1", "same", "/p/b.ttl")] : []);
    await emitCore("DiagnosticsChanged", { revision: 5, added: [], removed: [], changed: [], all: true });
    await new Promise((r) => setTimeout(r, 300));
    document.querySelector<HTMLElement>('[data-tool="problems"] .pr')?.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
    await until(() => ws?.tab(ws.active)?.key === "file:b.ttl");
    expect(shown()).toEqual(["same"]);
  });

  it("opening_a_row_whose_problem_went_says_so", async () => {
    const later = deferred<unknown>();
    const core = { revision: 4, text: null, page: (_: string | null): unknown => ({ revision: 4, total: 1, items: [problem("d1", "gone")] }) };
    mountPages(core);
    await until(() => shown().includes("gone"));
    core.revision = 5;
    core.page = () => later.promise;
    await emitCore("DiagnosticsChanged", { revision: 5, added: [], removed: [], changed: [], all: true });
    await new Promise((r) => setTimeout(r, 300));
    document.querySelector<HTMLElement>('[data-tool="problems"] .pr')?.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
    await until(() => noticeText(ws) === "Problem No Longer Exists");
    later.resolve({ revision: 5, total: 1, items: [problem("d9", "another")] });
    expect(ws?.tabs.length).toBe(0);
  });
});
