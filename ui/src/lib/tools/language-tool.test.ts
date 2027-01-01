import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { flushSync, tick } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import type { AxiomMark, LanguageDetails, LanguagePage } from "../api/bindings";
import { entity, row } from "../fixtures";
import { foreign } from "../i18n/i18n.svelte";
import { uiSettings } from "../settings.svelte";
import { Workspace } from "../shell/workspace.svelte";
import LanguageTool from "./LanguageTool.svelte";
import { ToolLayout } from "./layout.svelte";
import { cleanUp, emitCore, mountTest, noticeText, pressAt, uiSettingsOf, until, windowKeys } from "../../test/helpers";


afterEach(() => cleanUp());

const LOCATION = {
  file: "/p/inv.ofn",
  line: 5,
  column: 1,
  range: null,
  doc: 3,
  axiom: { doc: 3, key: 7 },
  anchor: { type: "Row" as const, axiom: { doc: 3, key: 7 }, iri: null, literal: null },
  view: { type: "Ontology" as const, doc: 3 },
};

function details(doc: number, filtered: boolean): LanguageDetails {
  return {
    revision: 4,
    pending: false,
    doc,
    side: "Ontology",
    expressivity: "ALI",
    target_unavailable: null,
    targets: [{ text: "ALC", exceeded: true }],
    groups: [
      { key: { type: "Construct", letter: "I" }, title: foreign("Inverse Roles"), detail: null, met: null, count: filtered ? 0 : 1, total: 1 },
      { key: { type: "Profile", profile: "DL" }, title: foreign("OWL 2 DL"), detail: foreign("Met"), met: true, count: 0, total: 0 },
      { key: { type: "Profile", profile: "EL" }, title: foreign("OWL 2 EL"), detail: foreign("Not Met"), met: false, count: filtered ? 0 : 2, total: 2 },
    ],
    filtered,
  };
}

const PAGE: LanguagePage = {
  revision: 4,
  pending: false,
  total: 2,
  items: [
    { message: foreign("Uses an inverse property"), row: null, location: LOCATION, category: foreign("Inverse Property"), mark: null },
    { message: foreign("Is an axiom the profile does not allow"), row: null, location: LOCATION, category: foreign("Axiom Kind"), mark: null },
  ],
};

function mountTool(ui: Partial<Workspace["languageUi"]> = {}, pending = false, outside = false): { ws: Workspace; asked: { doc: unknown; filter: unknown }[]; paged: { n: number } } {
  const asked: { doc: unknown; filter: unknown }[] = [];
  const paged = { n: 0 };
  mockIPC((cmd, args) => {
    const a = args as Record<string, unknown>;
    if (cmd === "language_details") {
      asked.push({ doc: a.doc, filter: a.filter });
      return { ...details(a.doc as number, (a.filter as { views: unknown[] | null }).views !== null), pending, target_unavailable: outside ? foreign("Outside this project") : null };
    }
    if (cmd === "language_page") {
      paged.n++;
      return PAGE;
    }
    return null;
  });
  const ws = new Workspace();
  ws.project = { revision: 4, root: "/p", documents: [], current: 5, name: "p", has_settings: true };
  ws.current = 5;
  ws.languageUi = { ...ws.languageUi, ...ui };
  mountTest(LanguageTool, { target: document.body, props: { ws, layout: new ToolLayout() } });
  windowKeys(ws);
  flushSync();
  return { ws, asked, paged };
}

const q = (selector: string) => document.querySelector<HTMLElement>(`[data-tool="language"] ${selector}`);
const qa = (selector: string) => [...document.querySelectorAll<HTMLElement>(`[data-tool="language"] ${selector}`)];
const tabs = () => qa('[role="tab"]').map((e) => e.dataset.tab);

describe("language tool window", () => {
  it("a_target_outside_the_project_is_disabled_and_says_why", async () => {
    mountTool({}, false, true);
    await until(() => tabs().length === 3);
    const button = q(".targets .tag") as HTMLButtonElement;
    expect(button.disabled).toBe(true);
    expect(button.title).toBe("Outside this project");
    button.click();
    await tick();
    expect(document.querySelector('[role="dialog"]')).toBeNull();
  });

  it("content_without_a_click_the_current_ontology", async () => {
    // No click in the metrics: the window shows the current ontology at once, not a hint.
    const { asked } = mountTool();
    await until(() => tabs().length === 3);
    expect(asked[0].doc).toBe(5);
    expect(tabs()).toEqual(["name", "DL", "EL"]);
    expect(q(".empty")).toBeNull();
  });

  it("another_language_without_a_search_is_no_new_question", async () => {
    uiSettings.current = uiSettingsOf({ language: "English" });
    const { asked } = mountTool({ doc: 3 });
    await until(() => tabs().length === 3);
    const before = asked.length;
    uiSettings.current = uiSettingsOf({ language: "German" });
    await tick();
    expect(asked.length).toBe(before);
  });

  it("tabs_for_the_name_and_each_profile", async () => {
    const { ws } = mountTool({ doc: 3 });
    await until(() => tabs().length === 3);
    // The name: its constructs, the letter in calligraphy.
    expect(q('[role="tab"][aria-selected="true"]')?.dataset.tab).toBe("name");
    expect(q('[data-tab="name"] .dl')?.textContent).toBe("𝒜ℒℐ");
    await until(() => qa(".grp").length === 1);
    expect(q(".grp .gl")?.textContent).toBe("ℐ");
    expect(q(".grp .gt")?.textContent).toBe("Inverse Roles");
    // A met profile says so, an unmet one counts its violations and lists them.
    expect(q('[data-tab="DL"] .met')).not.toBeNull();
    expect(q('[data-tab="EL"] .vc')?.textContent).toBe("2");
    q('[data-tab="DL"]')?.click();
    await until(() => q(".empty.ok") !== null);
    expect(q(".empty.ok")?.textContent).toContain("Met: No Violations");
    q('[data-tab="EL"]')?.click();
    await until(() => qa(".it > .msg").length === 2);
    expect(ws.languageUi.tab).toBe("EL");
    // The targets of the side beside the tabs.
    expect(q(".targets .tag")?.textContent).toBe("ALC");
    // One line each, its kind small and grey at the end, as in the Problems window.
    expect(qa(".it .rule").map((e) => e.textContent)).toEqual(["Inverse Property", "Axiom Kind"]);
    // Tabs as the editor's: the active one framed.
    expect(q('[data-tab="EL"]')?.closest(".tab")?.classList.contains("on")).toBe(true);
    // The title stands left of the tabs: the first tab is not cut off at the edge as in the editor.
    expect(qa(".tab.first")).toHaveLength(0);
  });

  it("a_click_in_the_metrics_opens_the_tab_of_the_profile", async () => {
    const { ws } = mountTool();
    await until(() => tabs().length === 3);
    ws.explainLanguage(3, "Ontology", "EL");
    await until(() => qa(".it > .msg").length === 2);
    expect(q('[role="tab"][aria-selected="true"]')?.dataset.tab).toBe("EL");
  });

  it("double_click_opens_the_axiom", async () => {
    const { ws } = mountTool({ doc: 3, tab: "EL" });
    let revealed: unknown = null;
    ws.revealProblem = (where) => {
      revealed = where;
    };
    await until(() => qa(".it > .msg").length === 2);
    qa(".it")[0]?.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
    expect(revealed).toMatchObject({ view: { type: "Ontology", doc: 3 } });
  });

  it("filters_are_chips_and_the_side_a_switch", async () => {
    const { ws, asked } = mountTool({ doc: 3 });
    await until(() => tabs().length === 3);
    // The ontology is a chip; the side a switch of the editor tabs' kind.
    expect(qa(".fchip .fl").map((e) => e.textContent)).toEqual([ws.ontologyName(3)]);
    expect(q('[aria-label="Ontology or Imports Closure"] [aria-pressed="true"]')?.getAttribute("aria-label")).toBe("Ontology");
    q('[aria-label="Imports Closure"]')?.click();
    flushSync();
    expect(ws.languageUi.side).toBe("Closure");
    // Filtering by the foreground tabs is a filter like the others: a chip with what it leaves.
    q('[aria-label="Filter by the Foreground Tabs"]')?.click();
    await until(() => qa(".fchip .fl").some((e) => e.textContent === "Foreground Tabs"));
    // A toggle, and it looks pressed.
    expect(q('[aria-label="Filter by the Foreground Tabs"]')?.classList.contains("on")).toBe(true);
    expect(q('[aria-label="Filter by the Foreground Tabs"]')?.getAttribute("aria-pressed")).toBe("true");
    expect(asked.at(-1)?.filter).toMatchObject({ views: [] });
    expect(qa(".fchip").find((e) => e.textContent?.includes("Foreground Tabs"))?.textContent).toContain("0 of 1");
    expect(q(".hint")).toBeNull();
  });
});

describe("language tool window, follow-up", () => {
  it("search_field_asks_the_core", async () => {
    const { asked } = mountTool({ doc: 3, tab: "EL" });
    await until(() => qa(".it > .msg").length === 2);
    pressAt(document.querySelector<HTMLElement>('[data-tool="language"]'), { key: "f", ctrlKey: true, bubbles: true });
    await until(() => q('input[aria-label="Filter Language"]') !== null);
    const input = q('input[aria-label="Filter Language"]') as HTMLInputElement;
    input.value = "inverse";
    input.dispatchEvent(new Event("input", { bubbles: true }));
    await until(() => (asked.at(-1)?.filter as { text: string | null }).text === "inverse");
  });

  it("same_answer_keeps_the_items", async () => {
    // This mock returns identical details after a revision change; cached pages remain.
    const { ws, paged, asked } = mountTool({ doc: 3, tab: "EL" });
    await until(() => qa(".it > .msg").length === 2);
    const before = paged.n;
    const loads = asked.length;
    ws.revision++;
    await until(() => asked.length > loads);
    await new Promise((resolve) => setTimeout(resolve, 30));
    expect(paged.n).toBe(before);
    expect(qa(".it[aria-busy]").length).toBe(0);
  });
});

describe("keys of the language tree", () => {
  it("left_in_an_entry_selects_its_group", async () => {
    mountTool({ doc: 3 });
    await until(() => qa(".grp").length === 1);
    const list = q('[role="tree"]')!;
    const press = (key: string) => list.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
    press("Home");
    await tick();
    press("ArrowRight");
    await until(() => qa(".it > .msg").length > 0);
    press("ArrowDown");
    await tick();
    expect(q(".it.sel")).not.toBeNull();
    press("ArrowLeft");
    await tick();
    expect(q(".grp.sel")).not.toBeNull();
    expect(q(".it.sel")).toBeNull();
  });
});

describe("keys between the filter and the list of the language window", () => {
  it("arrow_down_and_escape_in_the_filter_go_to_the_list", async () => {
    mountTool({ tab: "EL" });
    await until(() => document.querySelector('[data-tool="language"] .tree') !== null);
    const list = document.querySelector<HTMLElement>('[data-tool="language"] [role="tree"]');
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

describe("pages of the language window as the model changes", () => {
  function deferred<T>() {
    let resolve!: (value: T) => void;
    const promise = new Promise<T>((done) => (resolve = done));
    return { promise, resolve };
  }

  const item = (text: string, line = 5, key = 7) => ({
    message: foreign(text),
    row: null,
    location: { ...LOCATION, line, axiom: { doc: 3, key } },
    category: foreign("Axiom Kind"),
    mark: null,
  });

  /** The EL tab of a document with one violation; `core` says what the core answers now. */
  function mountLanguage(core: { revision: number; pending?: boolean; count?: number; page: () => unknown }) {
    mockIPC((cmd, args) => {
      const a = args as Record<string, unknown>;
      if (cmd === "language_details") return { ...details(a.doc as number, false), revision: core.revision, pending: core.pending ?? false, groups: [{ key: { type: "Profile", profile: "EL" }, title: foreign("OWL 2 EL"), detail: foreign("Not Met"), met: false, count: core.count ?? 1, total: core.count ?? 1 }] };
      if (cmd === "language_page") return core.page();
      return null;
    }, { shouldMockEvents: true });
    const ws = new Workspace();
    ws.project = { revision: 4, root: "/p", documents: [], current: 5, name: "p", has_settings: true };
    ws.current = 5;
    ws.languageUi = { ...ws.languageUi, tab: "EL" };
    mountTest(LanguageTool, { target: document.body, props: { ws, layout: new ToolLayout() } });
    flushSync();
    return ws;
  }

  const shown = () => qa(".it > .msg").map((m) => m.textContent);

  it("another_violation_with_the_same_count_shows_once_its_page_comes", async () => {
    const later = deferred<unknown>();
    const core = { revision: 4, page: (): unknown => ({ revision: 4, pending: false, total: 1, items: [item("old axiom")] }) };
    const ws = mountLanguage(core);
    await until(() => shown().includes("old axiom"));
    core.revision = 5;
    core.page = () => later.promise;
    ws.revision++;
    await new Promise((r) => setTimeout(r, 100));
    // The row stays until the new page is there.
    expect(shown()).toEqual(["old axiom"]);
    later.resolve({ revision: 5, pending: false, total: 1, items: [item("new axiom")] });
    await until(() => shown().includes("new axiom"));
  });


  it("a_search_finds_by_the_new_names_at_the_same_revision", async () => {
    const core = { revision: 4, page: (): unknown => ({ revision: 4, pending: false, total: 1, items: [item("found by its label")] }) };
    const ws = mountLanguage(core);
    windowKeys(ws);
    mockWindows("main");
    ws.listen();
    try {
      await until(() => shown().includes("found by its label"));
      core.page = () => ({ revision: 4, pending: false, total: 1, items: [item("found by its short name")] });
      // Without a search nothing depends on the names.
      await emitCore("NamesChanged", { revision: 4 });
      await new Promise((r) => setTimeout(r, 50));
      expect(shown()).toEqual(["found by its label"]);
      core.page = () => ({ revision: 4, pending: false, total: 1, items: [item("found by its label")] });
      pressAt(document.querySelector<HTMLElement>('[data-tool="language"]'), { key: "f", ctrlKey: true, bubbles: true });
      await until(() => q('input[aria-label="Filter Language"]') !== null);
      const input = q('input[aria-label="Filter Language"]') as HTMLInputElement;
      input.value = "a:X1";
      input.dispatchEvent(new Event("input", { bubbles: true }));
      await new Promise((r) => setTimeout(r, 400));
      core.page = () => ({ revision: 4, pending: false, total: 1, items: [item("found by its short name")] });
      await emitCore("NamesChanged", { revision: 4 });
      await until(() => shown().join() === "found by its short name");
    } finally {
      ws.stop();
    }
  });

  /** A violation of the axiom `key`, whose row reads `name`. */
  const violating = (name: string, key: number, mark = `m${key}`) => ({
    message: foreign("Uses an inverse property"),
    row: axiomRow(name, key),
    location: { ...LOCATION, axiom: { doc: 3, key } },
    category: foreign("Axiom Kind"),
    mark,
  });
  const axiomRow = (name: string, key: number) => row(key, [entity(name, `http://e/${key}`)]);
  const readings = () => qa(".it .ax").map((axiom) => axiom.textContent);

  /** The EL tab with `items`, which the core computes again from revision 5 on, and how it answers for the axioms then. */
  function mountComputing(items: () => ReturnType<typeof violating>[], axiomsNow: (marks: AxiomMark[]) => unknown) {
    const core = { revision: 4, pending: false };
    const asked: AxiomMark[][] = [];
    mockIPC(
      (cmd, args) => {
        const count = items().length;
        if (cmd === "language_details") return { ...details(5, false), revision: core.revision, pending: core.pending, groups: [{ key: { type: "Profile", profile: "EL" }, title: foreign("OWL 2 EL"), detail: foreign("Not Met"), met: false, count, total: count }] };
        if (cmd === "language_page") return core.pending ? { revision: core.revision, pending: true, total: 0, items: [] } : { revision: core.revision, pending: false, total: count, items: items() };
        if (cmd === "language_axioms_now") {
          const { marks } = args as { marks: AxiomMark[] };
          asked.push(marks);
          return axiomsNow(marks);
        }
        return null;
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    const ws = new Workspace();
    ws.listen();
    ws.project = { revision: 4, root: "/p", documents: [], current: 5, name: "p", has_settings: true };
    ws.current = 5;
    ws.languageUi = { ...ws.languageUi, tab: "EL" };
    mountTest(LanguageTool, { target: document.body, props: { ws, layout: new ToolLayout() } });
    flushSync();
    /** The model changed; the core computes. */
    const change = () => {
      core.revision++;
      core.pending = true;
      ws.revision++;
    };
    const done = async () => {
      core.pending = false;
      await emitCore("LanguageChanged", { doc: 5 });
    };
    return { ws, asked, change, done };
  }

  const now = (name: string, key: number) => ({ row: axiomRow(name, key), location: { ...LOCATION, axiom: { doc: 3, key } } });

  it("a_violation_names_the_renamed_entity_without_emptying_the_list", async () => {
    let items = [violating("Machine", 1), violating("Process", 2), violating("Asset", 3)];
    // The first has a new name, the second states something else now, the third is gone.
    const { ws, asked, change, done } = mountComputing(() => items, () => ({ revision: 5, axioms: [now("machine tool", 1), null, null] }));
    try {
      await until(() => readings().length === 3);
      expect(readings()).toEqual(["Machine", "Process", "Asset"]);
      change();
      await until(() => readings()[0] === "machine tool");
      expect(asked).toEqual([[1, 2, 3].map((key) => ({ id: { doc: 3, key }, mark: `m${key}` }))]);
      expect(readings()).toEqual(["machine tool", "Process", "Asset"]);
      // What the old figures say of an axiom that is another one now is named as such.
      expect(qa(".it").map((it) => it.textContent?.includes("out of date"))).toEqual([false, true, true]);
      expect(document.querySelector('[role="progressbar"]')).not.toBeNull();
      items = [violating("machine tool", 1)];
      await done();
      await until(() => readings().length === 1);
      expect(q(".it")?.textContent).not.toContain("out of date");
      expect(asked).toHaveLength(1);
    } finally {
      ws.stop();
    }
  });

  it("a_violation_without_an_axiom_may_be_out_of_date_while_computing", async () => {
    const about = { message: foreign("Uses a reserved IRI"), row: null, location: { ...LOCATION, axiom: null }, category: foreign("IRI"), mark: null };
    const items = [violating("Machine", 1), about as never];
    const { ws, change, done } = mountComputing(() => items, () => ({ revision: 5, axioms: [now("Machine", 1)] }));
    try {
      const marks = () => qa(".it").map((it) => it.textContent?.includes("out of date"));
      await until(() => marks().length === 2);
      expect(marks()).toEqual([false, false]);
      change();
      await until(() => marks().includes(true));
      expect(marks()).toEqual([false, true]);
      await done();
      await until(() => !marks().includes(true));
    } finally {
      ws.stop();
    }
  });

  it("a_late_answer_for_the_names_leaves_a_newer_page", async () => {
    let items = [violating("Machine", 1)];
    const late = deferred<unknown>();
    const { ws, asked, change, done } = mountComputing(() => items, () => late.promise);
    try {
      await until(() => readings().length === 1);
      change();
      await until(() => asked.length === 1);
      items = [violating("Tool", 1)];
      await done();
      await until(() => readings()[0] === "Tool");
      late.resolve({ revision: 5, axioms: [now("in between", 1)] });
      await new Promise((r) => setTimeout(r, 20));
      expect(readings()).toEqual(["Tool"]);
    } finally {
      ws.stop();
    }
  });

  it("renaming_a_file_keeps_the_rows_the_selection_and_the_scroll", async () => {
    const items = Array.from({ length: 80 }, (_, key) => violating(`C${key}`, key));
    const { ws, asked, change, done } = mountComputing(() => items, (marks) => ({ revision: 5, axioms: marks.map(({ id }) => now(`C${id.key}`, id.key)) }));
    try {
      await until(() => readings().length > 20);
      const list = q('[role="tree"]')!;
      qa(".it")[3].click();
      list.scrollTop = 240;
      list.dispatchEvent(new Event("scroll"));
      await tick();
      const before = { rows: readings(), chosen: list.getAttribute("aria-activedescendant") };
      const same = () => {
        expect({ rows: readings(), chosen: list.getAttribute("aria-activedescendant") }).toEqual(before);
        expect(q('.it[aria-selected="true"] .ax')?.textContent).toBe("C3");
        expect(q('[role="tree"]')).toBe(list);
        expect(list.scrollTop).toBe(240);
      };
      // A document with another path is another version of it: everything is computed again.
      change();
      await until(() => asked.length === 1);
      await tick();
      same();
      await done();
      await until(() => q(".tree:not(.pending)") !== null);
      await new Promise((r) => setTimeout(r, 20));
      same();
    } finally {
      ws.stop();
    }
  });

  it("the_selection_stays_on_its_entry_as_others_come_and_go", async () => {
    const core = { revision: 4, count: 3, page: (): unknown => ({ revision: 4, pending: false, total: 3, items: [item("first", 5, 1), item("second", 6, 2), item("third", 7, 3)] }) };
    const ws = mountLanguage(core);
    await until(() => shown().length === 3);
    qa(".it")[1].click();
    await tick();
    const chosen = () => q('.it[aria-selected="true"] > .msg')?.textContent;
    expect(chosen()).toBe("second");
    // The entry before it goes, and the lines below move up.
    core.revision = 5;
    core.count = 2;
    core.page = () => ({ revision: 5, pending: false, total: 2, items: [item("second", 5, 2), item("third", 6, 3)] });
    ws.revision++;
    await until(() => shown().length === 2 && shown()[0] === "second");
    expect(chosen()).toBe("second");
  });

  it("the_selection_stays_on_its_entry_as_an_earlier_page_names_the_same_one", async () => {
    const front = deferred<unknown>();
    const many = (first: number, last: number, text: string) =>
      Array.from({ length: last - first }, (_, i) => item(first + i === last - 1 ? text : `${first + i}`, 5, first + i === last - 1 ? 999 : first + i));
    mockIPC((cmd, args) => {
      const a = args as Record<string, unknown>;
      if (cmd === "language_details") return { ...details(a.doc as number, false), groups: [{ key: { type: "Profile", profile: "EL" }, title: foreign("OWL 2 EL"), detail: foreign("Not Met"), met: false, count: 150, total: 150 }] };
      if (cmd !== "language_page") return null;
      const { offset } = a as { offset: number };
      return offset === 0 ? front.promise : { revision: 4, pending: false, total: 150, items: many(100, 150, "back") };
    });
    const ws = new Workspace();
    ws.project = { revision: 4, root: "/p", documents: [], current: 5, name: "p", has_settings: true };
    ws.current = 5;
    ws.languageUi = { ...ws.languageUi, tab: "EL" };
    mountTest(LanguageTool, { target: document.body, props: { ws, layout: new ToolLayout() } });
    await until(() => q('[role="tree"], [role="listbox"]') !== null);
    const list = q('[role="tree"], [role="listbox"]') as HTMLElement;
    list.focus();
    list.dispatchEvent(new KeyboardEvent("keydown", { key: "End", bubbles: true }));
    const chosen = () => q('.it[aria-selected="true"] > .msg')?.textContent;
    await until(() => chosen() === "back");
    // The same axiom is named in the page before, which comes later.
    front.resolve({ revision: 4, pending: false, total: 150, items: many(0, 100, "front") });
    await new Promise((r) => setTimeout(r, 50));
    expect(chosen()).toBe("back");
    // Up and down again: the page before is there, and the chosen row is still the last one.
    list.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowUp", bubbles: true }));
    await until(() => chosen() === "148");
  });

  it("completion_refreshes_a_pending_page_at_the_same_revision", async () => {
    const core = {
      revision: 4,
      pending: false,
      page: (): LanguagePage => ({ revision: core.revision, pending: false, total: 1, items: [item(core.revision === 4 || core.pending ? "old violation" : "new violation")] }),
    };
    const ws = mountLanguage(core);
    mockWindows("main");
    ws.listen();
    try {
      await until(() => shown().includes("old violation"));
      core.revision = 5;
      core.pending = true;
      ws.revision++;
      await until(() => q(".tree.pending") !== null);
      await tick();
      core.pending = false;
      await emitCore("LanguageChanged", { doc: 5 });
      await until(() => q(".tree:not(.pending)") !== null);
      await until(() => shown().includes("new violation"));
      expect(shown()).toEqual(["new violation"]);
    } finally {
      ws.stop();
    }
  });

  it("an_open_target_dialog_cannot_write_to_a_new_document", async () => {
    const { ws } = mountTool({ doc: 3, side: "Ontology" });
    await until(() => q(".targets .tag")?.textContent === "ALC");
    const writes: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd === "read_language_target") return "ALC";
      if (cmd === "set_language_targets") writes.push(args);
      if (cmd === "language_details") return { ...details(5, false), side: ws.languageUi.side };
      if (cmd === "language_page") return PAGE;
      return null;
    });
    q(".targets .tag")!.click();
    await until(() => document.querySelector(".tpop .btn.pri:enabled") !== null);
    document.querySelectorAll<HTMLButtonElement>(".tpop .mi")[2].click();
    await tick();
    ws.languageUi = { ...ws.languageUi, doc: 5 };
    await tick();
    document.querySelector<HTMLButtonElement>(".tpop .btn.pri")?.click();
    await tick();
    expect(writes).not.toContainEqual(expect.objectContaining({ doc: 5 }));
  });

  it("an_open_target_dialog_cannot_write_to_a_new_side", async () => {
    const { ws } = mountTool({ doc: 3, side: "Ontology" });
    await until(() => q(".targets .tag")?.textContent === "ALC");
    const writes: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd === "read_language_target") return "ALC";
      if (cmd === "set_language_targets") writes.push(args);
      if (cmd === "language_details") return { ...details(3, false), side: ws.languageUi.side };
      if (cmd === "language_page") return PAGE;
      return null;
    });
    q(".targets .tag")!.click();
    await until(() => document.querySelector(".tpop .btn.pri:enabled") !== null);
    document.querySelectorAll<HTMLButtonElement>(".tpop .mi")[2].click();
    await tick();
    ws.languageUi = { ...ws.languageUi, side: "Closure" };
    await tick();
    document.querySelector<HTMLButtonElement>(".tpop .btn.pri")?.click();
    await tick();
    expect(writes).not.toContainEqual(expect.objectContaining({ side: "Closure" }));
  });

  it("changing_the_document_prevents_navigation_to_the_previous_one", async () => {
    const later = deferred<LanguageDetails>();
    const { ws } = mountTool({ doc: 3, tab: "EL" });
    await until(() => qa(".it > .msg").length === 2);
    let requested = false;
    mockIPC((cmd) => {
      if (cmd === "language_details") {
        requested = true;
        return later.promise;
      }
      if (cmd === "language_page") return PAGE;
      return null;
    });
    let revealed: unknown = null;
    ws.revealProblem = (where) => { revealed = where; };
    ws.languageUi = { ...ws.languageUi, doc: 5 };
    await until(() => requested);
    q(".it")?.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
    await tick();
    later.resolve(details(5, false));
    expect(revealed).toBeNull();
  });

  it("an_item_opened_while_the_core_computes_opens_once_its_page_is_there", async () => {
    const core = { revision: 4, pending: false, page: (): unknown => ({ revision: core.revision, pending: core.pending, total: core.pending ? 0 : 1, items: core.pending ? [] : [item("here", 5)] }) };
    const ws = mountLanguage(core);
    mockWindows("main");
    ws.listen();
    try {
      let revealed = 0;
      ws.revealProblem = () => revealed++;
      await until(() => shown().includes("here"));
      core.revision = 5;
      core.pending = true;
      ws.revision++;
      await until(() => q(".tree.pending") !== null);
      q(".it")?.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
      await new Promise((r) => setTimeout(r, 30));
      expect(revealed).toBe(0);
      core.pending = false;
      await emitCore("LanguageChanged", { doc: 5 });
      await until(() => revealed === 1);
    } finally {
      ws.stop();
    }
  });

  it("opening_an_item_whose_place_went_says_so", async () => {
    const later = deferred<unknown>();
    const core = { revision: 4, page: (): unknown => ({ revision: 4, pending: false, total: 1, items: [item("here", 5)] }) };
    const ws = mountLanguage(core);
    await until(() => shown().includes("here"));
    core.revision = 5;
    core.page = () => later.promise;
    ws.revision++;
    await new Promise((r) => setTimeout(r, 100));
    q(".it")?.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
    await tick();
    expect(ws.tabs.length).toBe(0);
    later.resolve({ revision: 5, pending: false, total: 1, items: [item("elsewhere", 9, 8)] });
    await until(() => noticeText(ws) === "Item No Longer Exists");
    expect(ws.tabs.length).toBe(0);
  });
});

describe("figures that are computed again", () => {
  it("a_bar_shows_while_the_explanation_is_computed_again", async () => {
    mountTool({ doc: 3 }, true);
    await until(() => document.querySelector(".grp") !== null);
    expect(document.querySelector('[role="progressbar"]')?.getAttribute("aria-label")).toBe("Computing");
  });

  it("no_bar_once_the_explanation_stands", async () => {
    mountTool({ doc: 3 });
    await until(() => document.querySelector(".grp") !== null);
    expect(document.querySelector('[role="progressbar"]')).toBeNull();
  });
});
