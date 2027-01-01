// The tool windows Problems and Language with a selected row: problems of every severity, one at two places; the
// constructs of a description logic name with an open one, and what an axiom breaks of a profile.

import { type Component, mount, tick, unmount } from "svelte";
import { expect, test } from "vitest";
import { page, userEvent } from "vitest/browser";
import type { Arg, Diagnostic, LanguageDetails, LanguagePage, Location, ReferenceView, TokenDto } from "../api/bindings";
import { entity, row } from "../fixtures";
import { msg, oneOf, t } from "../i18n/i18n.svelte";
import { clearAnswers } from "../popup/answers";
import ContextPopup from "../popup/ContextPopup.svelte";
import { Hover } from "../popup/hover.svelte";
import { installTooltips, tipOwner } from "../popup/tooltip";
import { coreMock, LOOKS, MFG, mockApp, mounted, projectInfo, settled, shoot, until } from "../scene";
import { Workspace } from "../shell/workspace.svelte";
import { cleanUp, windowKeys } from "../../test/helpers";
import EntitiesTool from "./EntitiesTool.svelte";
import LanguageTool from "./LanguageTool.svelte";
import { ToolLayout } from "./layout.svelte";
import ProblemsTool from "./ProblemsTool.svelte";
import ProjectTool from "./ProjectTool.svelte";

const FILE = "/p/acme-mfg/ontologies/mfg.ttl";
const at = (line: number): Location => ({ file: FILE, line, column: 5, range: null, doc: 3, axiom: null, anchor: null, view: null });
const named = (value: string): Arg => ({ type: "Entity", value });

function problem(id: string, severity: Diagnostic["severity"], rule: string, message: Diagnostic["message"], lines: number[]): Diagnostic {
  return { id, rule, severity, locations: lines.map(at), message, detail: null, related: [], fixes: [], suppressible: true };
}
const PROBLEMS = [
  problem("d1", "Error", "import.unresolved", msg("problem-import-unresolved", { import: named("https://w3id.org/acme/qa/1.4.0") }), [12]),
  problem("d2", "Warning", "literal.no-language", msg("problem-no-language", { property: "comment" }), [27, 41]),
  problem("d3", "WeakWarning", "prefix.unused", msg("problem-prefix-unused", { prefix: { type: "Code", value: "prov:" } }), [4]),
  problem("d4", "Info", "annotation.missing-comment", msg("problem-missing-comment", { kind: oneOf("Class"), entity: named(`${MFG}Machine`) }), [60]),
];
const COUNTS = { error: 1, warning: 1, weak_warning: 1, info: 1 };

const DETAILS: LanguageDetails = {
  revision: 4,
  pending: false,
  doc: 3,
  side: "Ontology",
  expressivity: "ALCI",
  target_unavailable: null,
  targets: [{ text: "EL", exceeded: true }],
  groups: [
    { key: { type: "Construct", letter: "AL" }, title: msg("construct-title", { construct: oneOf("AL") }), detail: null, met: null, count: 0, total: 0 },
    { key: { type: "Construct", letter: "C" }, title: msg("construct-title", { construct: oneOf("C") }), detail: null, met: null, count: 1, total: 1 },
    { key: { type: "Construct", letter: "I" }, title: msg("construct-title", { construct: oneOf("I") }), detail: null, met: null, count: 2, total: 2 },
    { key: { type: "Profile", profile: "DL" }, title: msg("profile-group", { profile: "DL" }), detail: msg("profile-met"), met: true, count: 0, total: 0 },
    { key: { type: "Profile", profile: "EL" }, title: msg("profile-group", { profile: "EL" }), detail: msg("profile-not-met"), met: false, count: 2, total: 2 },
  ],
  filtered: false,
};
const AXIOM = row(86, [entity("Machine", `${MFG}Machine`), { type: "Space", text: " " }, { type: "Keyword", text: "SubClassOf" }, { type: "Space", text: " " }, { type: "Keyword", text: "not" }, { type: "Space", text: " " }, entity("Process", `${MFG}Process`)]);
const items = (profile: boolean): LanguagePage => ({
  revision: 4,
  pending: false,
  total: 2,
  items: [27, 41].map((line) => ({
    message: profile ? msg("violation-inverse") : null,
    row: AXIOM,
    location: at(line),
    category: profile ? msg("category-inverse") : null,
    mark: null,
  })),
});

function core(cmd: string, args: Record<string, unknown>): unknown {
  switch (cmd) {
    case "problem_summary":
      return { revision: 4, stand: 1, partial: false, mapping: false, positioned: true, failed: null, groups: [{ key: { type: "File", path: FILE, doc: 3 }, title: "ontologies/mfg.ttl", counts: COUNTS }] };
    case "problem_page":
      return { revision: 4, stand: 1, total: PROBLEMS.length, items: PROBLEMS };
    case "language_details":
      return DETAILS;
    case "language_page":
      return items((args.key as { type: string }).type === "Profile");
    default:
      return coreMock(cmd, args);
  }
}

/** The tool window, the tab of the Language window, how many rows it has, and the row to select. */
const TOOLS: { name: string; tool: Component<{ ws: Workspace; layout: ToolLayout }>; tab: string; rows: number; selected: number }[] = [
  { name: "problems", tool: ProblemsTool, tab: "name", rows: 4, selected: 1 },
  { name: "language", tool: LanguageTool, tab: "name", rows: 2, selected: 0 },
  { name: "language-profile", tool: LanguageTool, tab: "EL", rows: 2, selected: 0 },
];

for (const look of LOOKS) {
  for (const { name, tool, tab, rows, selected } of TOOLS) {
    test(`scene_tool_${name.replace("-", "_")}_${look.name}`, async () => {
      mockApp(look, core);
      const ws = new Workspace();
      ws.project = projectInfo();
      ws.current = 3;
      ws.languageUi = { ...ws.languageUi, doc: 3, tab, focus: tab === "name" ? "I" : null };
      await mounted(tool, { ws, layout: new ToolLayout() }, async () => {
        const app = document.getElementById("app") as HTMLElement;
        app.style.cssText = "width: 760px; height: 260px";
        const items = () => document.querySelectorAll<HTMLElement>(':is(.pr, .it)[role="treeitem"]');
        await until(() => items().length >= rows, `the rows of ${name}`);
        items()[selected]?.click();
        await tick();
        await settled();
        await shoot(page.elementLocator(app), `tool-${name}-${look.name}`);
      });
      ws.stop();
    });
  }
}

const referenceTo = (iri: string): ReferenceView => ({
  revision: 4,
  partial: false,
  iri,
  name: iri.slice(MFG.length),
  shown: { text: iri.slice(MFG.length), source: msg("name-from-fragment"), ambiguous: null },
  kinds: ["Class"],
  declared_in: null,
  editable: true,
  imported_from: null,
  deprecated: false,
  annotations: [],
  axioms: [],
  more_axioms: 0,
  usages: 1,
  namespace: MFG,
  paths: [],
});

/** The Language window with a long axiom, whose text is `whole`, and a short one; `find` searches it. Both begin with
 *  the keyword `lead`, if given. */
async function longAxiom(scene: (at: { rows: () => HTMLElement[]; find: (text: string) => Promise<void>; whole: string }) => Promise<void>, lead?: string) {
  const [CONTROLS, LONG] = [`${MFG}controls`, `${MFG}Long`];
  const label = "eine Maschine mit einer sehr langen Bezeichnung ".repeat(4).trim();
  const names: Record<string, string> = { [CONTROLS]: "steuert", [LONG]: label };
  const before: TokenDto[] = lead ? [{ type: "Keyword", text: lead }, { type: "Space", text: " " }] : [];
  const tokens = (subject: string) => [...before, entity(subject.slice(MFG.length), subject), { type: "Space" as const, text: " " }, { type: "Keyword" as const, text: "SubClassOf" }, { type: "Space" as const, text: " " }, entity("controls", CONTROLS)];
  mockApp(LOOKS[0], (cmd, args) => {
    if (cmd === "entity_names") return { revision: 4, settled: true, names: (args.iris as string[]).map((iri) => ({ text: names[iri] ?? "B", short: iri.slice(MFG.length), shared: null, own: true })) };
    if (cmd === "view_reference") return referenceTo(args.iri as string);
    if (cmd === "language_page") return { ...items(false), items: [LONG, `${MFG}B`].map((subject, i) => ({ ...items(false).items[i], row: row(86 + i, tokens(subject)) })) };
    return core(cmd, args);
  });
  const ws = new Workspace();
  ws.project = projectInfo();
  ws.current = 3;
  ws.languageUi = { ...ws.languageUi, doc: 3, tab: "name", focus: "I" };
  await mounted(LanguageTool, { ws, layout: new ToolLayout() }, async () => {
    (document.getElementById("app") as HTMLElement).style.cssText = "width: 760px; height: 260px";
    const rows = () => [...document.querySelectorAll<HTMLElement>('.it[role="treeitem"]:not([aria-busy])')];
    await until(() => rows().length === 2, "the rows");
    windowKeys(ws);
    rows()[0].closest<HTMLElement>('[role="tree"]')!.focus();
    await userEvent.keyboard("{ControlOrMeta>}f{/ControlOrMeta}");
    await until(() => document.querySelector('[role="search"] input') !== null, "the search field");
    const find = async (text: string) => userEvent.fill(document.querySelector<HTMLInputElement>('[role="search"] input')!, text);
    await scene({ rows, find, whole: `${lead ? `${lead} ` : ""}${label} SubClassOf steuert` });
  }).finally(cleanUp);
  ws.stop();
}

test("what_an_axiom_was_found_by_shows_however_long_the_axiom_is", async () => {
  await longAxiom(async ({ rows, find }) => {
    for (const text of ["controls", "long subclassof controls"]) {
      await find(text);
      await until(() => document.querySelector(".it .by mark")?.textContent?.toLowerCase() === text, `what was found by ${text}`);
      await settled();
      const edge = rows()[0].getBoundingClientRect();
      const mark = document.querySelector(".it .by mark")!;
      for (const box of mark.getClientRects()) {
        expect(box.right, text).toBeLessThanOrEqual(edge.right);
        expect(box.bottom, text).toBeLessThanOrEqual(edge.bottom);
        expect(mark.contains(document.elementFromPoint(box.right - 2, (box.top + box.bottom) / 2)), `${text} is not cut off`).toBe(true);
      }
    }
    // Close behind a short axiom.
    await find("controls");
    await until(() => rows()[1]?.querySelector(".by mark") != null, "the short axiom");
    await settled();
    const [axiom, by] = [".ax", ".by"].map((selector) => rows()[1].querySelector(selector)!);
    const words = [...axiom.querySelectorAll("*")].filter((element) => !by.contains(element) && !element.contains(by)).map((element) => element.getBoundingClientRect().right);
    expect(by.getBoundingClientRect().left - Math.max(...words)).toBeLessThan(16);
  });
});

test("a_cut_axiom_has_its_whole_text_as_its_tooltip", async () => {
  await longAxiom(async ({ rows, find, whole }) => {
    const tips = () => rows().map((row) => row.querySelector(".ax")!.getAttribute("data-tip"));
    await until(() => tips()[0] !== null, "the tooltip of the long axiom");
    expect(tips()).toEqual([whole, null]);
    // A hit where the axiom is cut off; what it was found by keeps its own tooltip.
    await find("steuert");
    await until(() => document.querySelector(".ax mark") !== null, "the hit");
    await settled();
    expect(tips()).toEqual([whole, null]);
    await find("controls");
    await until(() => document.querySelector(".by mark") !== null, "what it was found by");
    await settled();
    expect(tips()[0]).toBe(whole);
    expect(tipOwner(document.querySelector(".by mark"))?.getAttribute("data-tip")).toBe(t("found-by"));
  });
});

/** The pointer over a cut axiom that begins with a keyword, in a window with popups and tooltips after the waits of the
 *  user's settings: `to` moves it onto the keyword or the name after it. */
async function pointedAt(scene: (at: { to: (what: "keyword" | "name") => Promise<void>; popup: () => boolean; tip: () => string | null; whole: string }) => Promise<void>) {
  installTooltips();
  const tooltip = [...document.querySelectorAll<HTMLElement>(".tip")].at(-1)!;
  await longAxiom(async ({ rows, whole }) => {
    // The page began empty.
    document.body.append(tooltip);
    const hover = new Hover(() => undefined);
    const detach = hover.attach(document);
    const popups = mount(ContextPopup, { target: document.body, props: { hover, revision: 4, tagClass: () => "" } });
    try {
      const axiom = rows()[0].querySelector(".ax")!;
      await until(() => axiom.hasAttribute("data-tip"), "the tooltip of the long axiom");
      await scene({
        to: (what) => userEvent.hover(axiom.querySelector(what === "name" ? "[data-ref]" : ".k-Keyword")!, { position: { x: 5, y: 5 } }),
        popup: () => document.querySelector("[data-popup]") !== null,
        tip: () => (tooltip.hidden ? null : tooltip.textContent),
        whole,
      });
    } finally {
      detach();
      await unmount(popups);
      clearAnswers();
    }
  }, "not");
}

/** Longer than both the popup and the tooltip wait. */
const bothWaited = () => new Promise((done) => setTimeout(done, 900));

test("a_name_in_a_cut_axiom_shows_its_popup_without_the_tooltip_of_the_axiom", async () => {
  await pointedAt(async ({ to, popup, tip, whole }) => {
    await to("name");
    await bothWaited();
    expect([popup(), tip()]).toEqual([true, null]);
    // Back on the axiom beside the name, the popup goes and the tooltip may come.
    await to("keyword");
    await until(() => tip() !== null, "the tooltip");
    expect([popup(), tip()]).toEqual([false, whole]);
  });
});

test("the_tooltip_of_a_cut_axiom_goes_when_the_popup_of_a_name_in_it_opens", async () => {
  await pointedAt(async ({ to, popup, tip, whole }) => {
    await to("keyword");
    await bothWaited();
    expect([popup(), tip()]).toEqual([false, whole]);
    await to("name");
    await bothWaited();
    expect([popup(), tip()]).toEqual([true, null]);
  });
});

for (const { name, tool, tab, rows, above } of [
  { ...TOOLS[0], above: ".cnts" },
  { ...TOOLS[1], above: ".grp .cnt" },
  { ...TOOLS[2], above: ".targets" },
]) {
  test(`rows_end_where_what_is_above_them_ends: ${name}`, async () => {
    mockApp(LOOKS[0], (cmd, args) => (cmd === "language_page" ? items(true) : core(cmd, args)));
    const ws = new Workspace();
    ws.project = projectInfo();
    ws.current = 3;
    ws.languageUi = { ...ws.languageUi, doc: 3, tab, focus: tab === "name" ? "I" : null };
    await mounted(tool, { ws, layout: new ToolLayout() }, async () => {
      (document.getElementById("app") as HTMLElement).style.cssText = "width: 760px; height: 260px";
      const ends = (selector: string) => [...document.querySelectorAll<HTMLElement>(selector)].map((element) => element.getBoundingClientRect().right);
      const row = ':is(.pr > .where, .it > .rule)';
      await until(() => ends(row).length >= rows, `the rows of ${name}`);
      await settled();
      const all = [...ends(above), ...ends(row)];
      expect(all.length).toBeGreaterThan(rows);
      expect(new Set(all.map(Math.round)).size, all.join()).toBe(1);
    });
    ws.stop();
  });
}

for (const { name, tool, title, level } of [
  { name: "problems", tool: ProblemsTool, title: "Problems", level: "2" },
  { name: "language", tool: LanguageTool, title: "Language", level: "2" },
]) {
  test(`the_list_of_a_tool_window_is_one_tree_that_names_its_row: ${name}`, async () => {
    mockApp(LOOKS[0], core);
    const ws = new Workspace();
    ws.project = projectInfo();
    ws.current = 3;
    ws.languageUi = { ...ws.languageUi, doc: 3, tab: "name", focus: "I" };
    await mounted(tool as Component<{ ws: Workspace; layout: ToolLayout }>, { ws, layout: new ToolLayout() }, async () => {
      const app = document.getElementById("app") as HTMLElement;
      app.style.cssText = "width: 760px; height: 260px";
      const items = () => document.querySelectorAll<HTMLElement>(':is(.pr, .it)[role="treeitem"]:not([aria-busy])');
      await until(() => items().length > 1, "the rows");
      const trees = document.querySelectorAll<HTMLElement>('[role="tree"]');
      expect([...trees].map((tree) => tree.getAttribute("aria-label"))).toEqual([title]);
      const [tree] = trees;
      const told = () => document.getElementById(tree.getAttribute("aria-activedescendant") ?? "");
      tree.focus();
      await userEvent.keyboard("{Home}");
      await settled();
      expect(told()?.getAttribute("aria-level")).toBe("1");
      expect(told()?.matches(".grp")).toBe(true);
      items()[1].click();
      await settled();
      expect(told()).toBe(items()[1]);
      expect(told()?.getAttribute("aria-level")).toBe(level);
      expect(told()?.getAttribute("aria-posinset")).toBe("2");
      expect(told()?.getAttribute("aria-setsize")).toBe(String(items().length));
      // The rows are no stops of Tab: from one the focus would go back to the tree, and Tab would never leave it.
      expect(document.activeElement).toBe(tree);
      await userEvent.keyboard("{Tab}");
      expect(document.activeElement).not.toBe(tree);
    });
    ws.stop();
  });
}

/** The lists of the tool windows, whether several rows can be selected, and which rows open for enough of them. */
const LISTS = [
  { name: "entities", tool: EntitiesTool, several: true, unfold: [0, 1] },
  { name: "project", tool: ProjectTool, several: true, unfold: [] },
  { name: "problems", tool: ProblemsTool, several: false, unfold: [] },
  { name: "language", tool: LanguageTool, several: false, unfold: [] },
];
const rowsOf = () => [...document.querySelectorAll<HTMLElement>('[role="tree"] [role="treeitem"]:not([aria-busy])')];
const groundOf = (element: HTMLElement) => getComputedStyle(element).backgroundColor;
const framed = (element: HTMLElement) => getComputedStyle(element).boxShadow !== "none";
const chosenIn = (rows: HTMLElement[]) => rows.flatMap((row, i) => (row.getAttribute("aria-selected") === "true" ? [i] : []));

const CASES = LOOKS.filter(({ language }) => language === "English").flatMap((look) => LISTS.map((list) => ({ ...list, look })));

/** Runs `scene` on the list of `CASES`. */
async function onList({ tool, unfold, look }: (typeof CASES)[number], scene: (tree: HTMLElement, ws: Workspace) => Promise<void>) {
  mockApp(look, core);
  const ws = new Workspace();
  ws.project = projectInfo();
  ws.current = 3;
  ws.languageUi = { ...ws.languageUi, doc: 3, tab: "name", focus: null };
  await mounted(tool as Component<{ ws: Workspace; layout: ToolLayout }>, { ws, layout: new ToolLayout() }, async () => {
    (document.getElementById("app") as HTMLElement).style.cssText = "width: 500px; height: 400px";
    await until(() => rowsOf().length > 1, "the rows");
    for (const at of unfold) {
      const before = rowsOf().length;
      document.querySelectorAll<HTMLElement>(".tchev")[at].click();
      await until(() => rowsOf().length > before, "the rows below");
    }
    await settled();
    await scene(document.querySelector<HTMLElement>('[role="tree"]')!, ws);
  });
  ws.stop();
}

for (const list of CASES) {
  const { name, several, look } = list;
  test(`the_same_background_means_selected_in_every_list: ${name}, ${look.name}`, () =>
    onList(list, async (tree) => {
      const probe = document.createElement("i");
      document.body.append(probe);
      const color = (token: string) => ((probe.style.background = `var(${token})`), getComputedStyle(probe).backgroundColor);
      const [active, idle] = [color("--bg-select"), color("--bg-select-idle")];
      probe.remove();
      const having = (ground: string) => rowsOf().flatMap((row, i) => (groundOf(row) === ground ? [i] : []));
      tree.focus();
      await userEvent.keyboard("{ArrowDown}{ArrowDown}");
      await settled();
      const chosen = chosenIn(rowsOf());
      expect(chosen).toHaveLength(1);
      expect(having(active)).toEqual(chosen);
      // The pointer over it changes nothing.
      await userEvent.hover(rowsOf()[chosen[0]]);
      expect(having(active)).toEqual(chosen);
      tree.blur();
      await settled();
      expect(having(idle)).toEqual(chosen);
      expect(having(active)).toEqual([]);
    }));

  test(`the_frame_shows_only_where_the_keyboard_is_elsewhere: ${name}, ${look.name}`, () =>
    onList(list, async (tree) => {
      tree.focus();
      await userEvent.keyboard("{Home}{ArrowDown}");
      await settled();
      expect(chosenIn(rowsOf())).toEqual([1]);
      expect(rowsOf().filter(framed)).toEqual([]);
      if (!several) return;
      await userEvent.keyboard("{Shift>}{ArrowDown}{/Shift}");
      await settled();
      expect(chosenIn(rowsOf())).toEqual([1, 2]);
      expect(rowsOf().filter(framed)).toEqual([]);
      // Taken out of the selection, the row keeps the keyboard.
      await userEvent.click(rowsOf()[2].querySelector<HTMLElement>(".tmain")!, { modifiers: ["ControlOrMeta"] });
      await settled();
      expect(chosenIn(rowsOf())).toEqual([1]);
      expect(rowsOf().filter(framed)).toEqual([rowsOf()[2]]);
      expect(tree.getAttribute("aria-activedescendant")).toBe(rowsOf()[2].id);
      tree.blur();
      await settled();
      expect(rowsOf().filter(framed)).toEqual([]);
    }));

  test(`a_list_without_a_chosen_row_shows_the_focus_itself: ${name}, ${look.name}`, () =>
    onList(list, async (tree) => {
      // As Tab brings the focus; opening rows has selected none.
      for (let steps = 0; steps < 20 && document.activeElement !== tree; steps++) await userEvent.keyboard("{Tab}");
      expect(document.activeElement).toBe(tree);
      await settled();
      expect(tree.hasAttribute("aria-activedescendant")).toBe(false);
      expect(getComputedStyle(tree).outlineStyle).toBe("solid");
      await userEvent.keyboard("{ArrowDown}");
      await settled();
      expect(tree.hasAttribute("aria-activedescendant")).toBe(true);
      expect(getComputedStyle(tree).outlineStyle).toBe("none");
    }));

  test(`the_open_tab_leaves_no_mark_in_the_lists: ${name}, ${look.name}`, () =>
    onList(list, async (_, ws) => {
      const looks = () => rowsOf().map((row) => [row.className, groundOf(row), getComputedStyle(row).boxShadow, row.getAttribute("aria-selected")]);
      const before = looks();
      if (name === "project") ws.openTab({ type: "file", path: "README.md" }, "README.md", "File");
      else ws.openTab({ type: "entity", iri: `${MFG}Machine` }, "Machine", "Class");
      await settled();
      expect(looks()).toEqual(before);
    }));
}

for (const look of LOOKS.filter(({ language }) => language === "English"))
  test(`a_folder_files_are_dropped_on_shows_it_also_when_selected: ${look.name}`, () =>
    onList({ ...LISTS.find(({ name }) => name === "project")!, look }, async (tree, ws) => {
      const probe = document.createElement("i");
      document.body.append(probe);
      probe.style.background = "var(--bg-drop)";
      const drop = getComputedStyle(probe).backgroundColor;
      probe.remove();
      tree.focus();
      await userEvent.keyboard("{Home}");
      ws.dropFolder = "";
      await settled();
      expect(chosenIn(rowsOf())).toEqual([0]);
      expect(rowsOf().map((row) => groundOf(row) === drop).slice(0, 2)).toEqual([true, false]);
      tree.blur();
      await settled();
      expect(groundOf(rowsOf()[0])).toBe(drop);
      ws.dropFolder = null;
    }));

test("what_hides_a_problem_stands_above_the_list", async () => {
  mockApp(LOOKS[0], (cmd, args) => (cmd === "problem_spot" ? { revision: 4, stand: 1, spot: { type: "Hidden", by: ["Severities"] } } : core(cmd, args)));
  const ws = new Workspace();
  ws.project = projectInfo();
  ws.current = 3;
  ws.openTool = () => {};
  await mounted(ProblemsTool, { ws, layout: new ToolLayout() }, async () => {
    (document.getElementById("app") as HTMLElement).style.cssText = "width: 760px; height: 260px";
    await until(() => document.querySelector(".grp") !== null, "the groups");
    ws.showProblems(["d9"]);
    await until(() => document.querySelector(".note") !== null, "what hides it");
    await settled();
    const note = document.querySelector(".note")!.getBoundingClientRect();
    expect(note.height).toBeGreaterThan(10);
    expect(document.querySelector(".grp")!.getBoundingClientRect().top).toBeGreaterThanOrEqual(note.bottom);
  });
  ws.stop();
});

for (const look of LOOKS)
  test(`scene_tool_entities_hidden_${look.name}`, async () => {
    const all = (args: Record<string, unknown>) => (args.scope as { mode: string }).mode === "All";
    mockApp(look, (cmd, args) => (cmd === "entity_path" ? (all(args) ? { kind: "Class", path: [`${MFG}Machine`], places: [0] } : null) : core(cmd, args)));
    const ws = new Workspace();
    ws.project = projectInfo();
    ws.current = 3;
    ws.setToolScope("entities", { mode: "Current", chosen: [] });
    await mounted(EntitiesTool, { ws, layout: new ToolLayout(), locate: { iri: `${MFG}Machine` } }, async () => {
      const app = document.getElementById("app") as HTMLElement;
      app.style.cssText = "width: 300px; height: 220px";
      await until(() => document.querySelector(".note") !== null, "what hides it");
      await settled();
      const note = document.querySelector(".note")!.getBoundingClientRect();
      const body = document.querySelector(".pane-b")!.getBoundingClientRect();
      const tree = document.querySelector('[role="tree"]')!.getBoundingClientRect();
      expect(tree.top).toBeGreaterThanOrEqual(note.bottom);
      expect(tree.bottom).toBeLessThanOrEqual(body.bottom);
      // The button is whole also in a narrow window.
      expect(document.querySelector(".note button")!.getBoundingClientRect().right).toBeLessThanOrEqual(note.right);
      await shoot(page.elementLocator(app), `tool-entities-hidden-${look.name}`);
    });
    ws.stop();
  });

test("a_message_breaks_between_its_words_not_in_a_name", async () => {
  const PROBLEM = problem("d1", "Error", "project.duplicate-ontology-iri", msg("problem-duplicate-ontology-iri", { file: { type: "File", value: FILE }, iris: named("http://example.org/bfo.owl") }), [12]);
  mockApp(LOOKS[0], (cmd, args) => (cmd === "problem_page" ? { revision: 4, stand: 1, total: 1, items: [PROBLEM] } : core(cmd, args)));
  const ws = new Workspace();
  ws.project = projectInfo();
  await mounted(ProblemsTool, { ws, layout: new ToolLayout() }, async () => {
    const app = document.getElementById("app") as HTMLElement;
    const name = () => document.querySelector<HTMLElement>(".pr [data-ref]");
    await until(() => name() !== null, "the row");
    const broken: number[] = [];
    for (let width = 420; width <= 760; width += 10) {
      app.style.cssText = `width: ${width}px; height: 260px`;
      await settled();
      if ((name()?.getClientRects().length ?? 0) > 1) broken.push(width);
    }
    expect(broken, "widths that break the name").toEqual([]);
    // What does not fit goes on in the next line, not behind an ellipsis.
    app.style.cssText = "width: 420px; height: 260px";
    await settled();
    const message = document.querySelector<HTMLElement>(".pr > .msg")!;
    expect(message.scrollWidth).toBeLessThanOrEqual(message.clientWidth);
    expect(message.offsetHeight).toBeGreaterThan(30);
  });
  ws.stop();
});
