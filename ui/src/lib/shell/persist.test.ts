import { shownAt } from "../fixtures";
import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { afterEach, describe, expect, it } from "vitest";
import type { AxiomIdDto, ProjectInfo, WindowPart } from "../api/bindings";
import { ToolLayout } from "../tools/layout.svelte";
import { EditorGroups } from "./groups.svelte";
import { AxiomKeys, Persister, restoreLook, restoreTabs, windowPart } from "./persist.svelte";
import { FOCUS, Workspace } from "./workspace.svelte";
import { foreign } from "../i18n/i18n.svelte";

afterEach(() => {
  clearMocks();
});

function project(): ProjectInfo {
  return {
    revision: 4,
    root: "C:\\p",
    documents: [
      { id: 3, path: shownAt("C:\\p\\onto\\a.ttl"), key: "onto/a.ttl", name: "", format: "Turtle", keeps_text: true, origin: { type: "Project" } },
      { id: 5, path: shownAt("C:\\p\\b.owl"), key: "b.owl", name: "", format: "RDF/XML", keeps_text: true, origin: { type: "Project" } },
    ],
    current: 3,
    name: "p",
    has_settings: true,
  };
}

/** The core's stable keys: `path#key`; those of `unknown` are not found any more. */
function core(unknown: string[] = [], files: string[] = ["notes.md"]) {
  mockWindows("main");
  mockIPC((cmd, args) => {
    const a = args as Record<string, unknown>;
    switch (cmd) {
      case "axiom_keys":
        return (a.ids as AxiomIdDto[]).map((id) => `doc${id.doc}#k${id.key}`);
      case "find_axioms":
        return (a.keys as string[]).map((key) => {
          if (unknown.includes(key)) return null;
          const match = /^doc(\d+)#k(\d+)$/.exec(key);
          return match ? { doc: Number(match[1]), key: Number(match[2]) } : null;
        });
      case "read_file":
        if (!files.includes(a.path as string)) throw { code: "Io", message: foreign("gone"), rejection: null, field: null, unsaved: null };
        return { path: a.path, text: "notes", hash: "h" };
      default:
        return null;
    }
  });
}

/** A window with an ontology tab (folding, scroll, focus), an entity tab in a second group, a text tab. */
function window(): { ws: Workspace; layout: ToolLayout } {
  const ws = new Workspace();
  ws.project = project();
  const a = ws.openTab({ type: "ontology", doc: 3 });
  const tab = ws.tab(a ?? ws.active);
  if (!tab) throw new Error("no tab");
  tab.folding.collapsed = new Set(["header"]);
  tab.folding.expanded = new Set(["r:3:86", "n:3:86:0"]);
  tab.scrollTop = 120;
  tab.focus = "r:3:86";
  ws.openTab({ type: "entity", iri: "http://e/Machine" }, "Machine", "Class");
  const entity = ws.active;
  if (entity) ws.editors.split(entity, ws.editors.focused, "right");
  ws.openTab({ type: "file", path: "notes.md" });
  ws.pinIri = false;
  ws.tabScroll = { [ws.editors.focused]: 40 };
  ws.trees = { entities: { open: ["kind:Class"], selected: "kind:Class", selection: [] } };
  const layout = new ToolLayout();
  layout.moveTo("project", "br");
  layout.held = { side: "left", size: 250, room: 900 };
  return { ws, layout };
}

async function roundtrip(part: WindowPart, unknown: string[] = [], files?: string[]): Promise<{ ws: Workspace; layout: ToolLayout }> {
  core(unknown, files);
  const ws = new Workspace();
  const layout = new ToolLayout();
  restoreLook(ws, layout, part);
  ws.project = project();
  await restoreTabs(ws, part);
  return { ws, layout };
}

describe("UI state", () => {
  it("documents_are_saved_and_found_by_the_key_of_the_core", async () => {
    // The core names the file; the UI does not derive it from the path, which differs in case here.
    core();
    const { ws, layout } = window();
    if (!ws.project) throw new Error("no project");
    ws.project = {
      ...ws.project,
      root: "c:\\P",
      documents: ws.project.documents.map((d) => (d.id === 3 ? { ...d, path: shownAt("C:\\p\\onto\\a.ttl") } : d)),
    };
    const part = await windowPart(ws, layout);
    expect(part?.tabs?.[0].target).toEqual({ type: "Ontology", path: "onto/a.ttl" });
  });

  it("roundtrip_layout_groups_tabs_folding", async () => {
    core();
    const { ws, layout } = window();
    const part = await windowPart(ws, layout);
    if (!part) throw new Error("no part");
    // Documents by their path, axioms by their stable keys.
    expect(part.tabs?.[0].target).toEqual({ type: "Ontology", path: "onto/a.ttl" });
    expect(part.tabs?.[0].expanded).toEqual(["r|doc3#k86|", "n|doc3#k86|:0"]);
    expect(part.tabs?.[0].focus).toBe("r|doc3#k86|");

    const back = await roundtrip(JSON.parse(JSON.stringify(part)) as WindowPart);
    expect(back.ws.tabs.map((t) => [t.id, t.target, t.mode])).toEqual(ws.tabs.map((t) => [t.id, t.target, t.mode]));
    const tab = back.ws.tabs[0];
    expect([...tab.folding.collapsed]).toEqual(["header"]);
    expect([...tab.folding.expanded]).toEqual(["r:3:86", "n:3:86:0"]);
    expect([tab.scrollTop, tab.focus]).toEqual([120, "r:3:86"]);
    expect(back.ws.editors.snapshot()).toEqual(ws.editors.snapshot());
    expect(back.layout.tools.project.slot).toBe("br");
    expect(back.layout.held).toEqual({ side: "left", size: 250, room: 900 });
    expect(back.ws.tabScroll).toEqual(ws.tabScroll);
    expect(back.ws.trees).toEqual(ws.trees);
  });

  it("what_the_problems_window_shows_is_restored", async () => {
    core();
    const { ws, layout } = window();
    ws.problemsUi = { collapsed: ["project"], allCollapsed: { entity: ["tab:entity:http://e/#A"] }, severities: ["Error"], foreground: true, rules: true };
    const part = await windowPart(ws, layout);
    const back = await roundtrip(JSON.parse(JSON.stringify(part)) as WindowPart);
    expect(back.ws.problemsUi).toEqual(ws.problemsUi);
  });

  it("groups_closed_one_by_one_by_an_older_version_stay_closed", async () => {
    core();
    const { ws, layout } = window();
    const part = JSON.parse(JSON.stringify(await windowPart(ws, layout))) as WindowPart;
    part.problems = { collapsed: ["project", "/p/a.ttl"], severities: [], foreground: false, rules: false, grouping: "file" };
    expect((await roundtrip(part)).ws.problemsUi).toMatchObject({ collapsed: ["project", "/p/a.ttl"], allCollapsed: {} });
  });

  it("what_the_problems_are_grouped_by_is_restored", async () => {
    core();
    const { ws, layout } = window();
    ws.problemGrouping = "entity";
    const part = JSON.parse(JSON.stringify(await windowPart(ws, layout))) as WindowPart;
    expect((await roundtrip(part)).ws.problemGrouping).toBe("entity");
    // One this version does not know, and none in a file of an older one.
    for (const grouping of ["rule", undefined]) {
      expect((await roundtrip({ ...part, problems: { ...part.problems!, grouping } })).ws.problemGrouping).toBe("file");
    }
  });

  it("focus_mode_and_pin_restored", async () => {
    core();
    const { ws, layout } = window();
    ws.toggleFocus();
    ws.select({ type: "entity", iri: "http://e/Process" }, "Process", "Class");
    expect(ws.focusTab?.id).toBe(FOCUS);
    const part = await windowPart(ws, layout);
    if (!part) throw new Error("no part");
    const back = await roundtrip(part);
    expect(back.ws.focusMode).toBe(true);
    expect(back.ws.focusTab?.target).toEqual({ type: "entity", iri: "http://e/Process" });
    expect(back.ws.pinIri).toBe(false);
  });

  it("missing_file_tab_dropped", async () => {
    core();
    const { ws, layout } = window();
    const part = await windowPart(ws, layout);
    if (!part) throw new Error("no part");
    // b.owl was not open; a.ttl is gone between two sessions, and so is notes.md: their tabs drop alone.
    if (part.tabs?.[0]) part.tabs[0].target = { type: "Ontology", path: "onto/gone.ttl" };
    const back = await roundtrip(part, [], []);
    expect(back.ws.tabs.map((t) => t.target)).toEqual([{ type: "entity", iri: "http://e/Machine" }]);
    // The entity tab's group survives, the others name no tab any more.
    expect(back.ws.editors.groupOf(back.ws.tabs[0].id)).not.toBeNull();
  });

  it("unknown_axiom_keys_dropped_silently", async () => {
    core();
    const { ws, layout } = window();
    const part = await windowPart(ws, layout);
    if (!part) throw new Error("no part");
    // The axiom changed between two sessions: what was kept of it goes, the rest stays, no message.
    const back = await roundtrip(part, ["doc3#k86"]);
    const tab = back.ws.tabs[0];
    expect([...tab.folding.expanded]).toEqual([]);
    expect(tab.focus).toBeNull();
    expect([...tab.folding.collapsed]).toEqual(["header"]);
    expect(back.ws.error).toBe("");
  });

  it("nothing_kept_while_opening", async () => {
    core();
    const { ws, layout } = window();
    ws.opening = true;
    expect(await windowPart(ws, layout)).toBeNull();
  });
});

describe("opening", () => {
  it("tabs_stay_while_project_opens", async () => {
    core();
    const { ws: before, layout } = window();
    const part = await windowPart(before, layout);
    if (!part) throw new Error("no part");
    // The core takes its time to find the rows that were open (GO: the keys of 1.5 million components).
    let release: () => void = () => {};
    const held = new Promise<void>((resolve) => (release = resolve));
    mockIPC(async (cmd, args) => {
      const a = args as Record<string, unknown>;
      if (cmd === "find_axioms") {
        await held;
        return (a.keys as string[]).map((key) => {
          const match = /^doc(\d+)#k(\d+)$/.exec(key);
          return match ? { doc: Number(match[1]), key: Number(match[2]) } : null;
        });
      }
      if (cmd === "read_file") return { path: a.path, text: "notes", hash: "h" };
      return null;
    });
    const ws = new Workspace();
    restoreLook(ws, new ToolLayout(), part);
    ws.project = project();
    const done = restoreTabs(ws, part);
    // In the same step as the project: every tab and group stands, the rows that were open come later.
    expect(ws.tabs.map((t) => t.id)).toEqual(before.tabs.map((t) => t.id));
    expect(ws.editors.snapshot()).toEqual(before.editors.snapshot());
    const first = ws.tabs[0];
    expect([...first.folding.expanded]).toEqual([]);
    release();
    await done;
    expect([...(ws.tab(first.id)?.folding.expanded ?? [])]).toEqual(["r:3:86", "n:3:86:0"]);
    expect(ws.tab(first.id)?.focus).toBe("r:3:86");
  });
});

describe("persistence after failures and changes", () => {
  it("a_state_whose_sending_failed_is_sent_again", async () => {
    mockWindows("main");
    let sends = 0;
    mockIPC((cmd) => {
      if (cmd === "set_workspace_part") {
        sends++;
        throw new Error("transport failed");
      }
      return null;
    });
    const part = { tabs: [] } as unknown as WindowPart;
    const persister = new Persister(new Workspace(), async () => part);
    await persister.flush();
    await persister.flush();
    expect(sends).toBe(2);
  });

  it("what_changed_right_before_a_window_closes_is_kept", async () => {
    mockWindows("main");
    const calls: string[] = [];
    let focus = 0;
    mockIPC((cmd, args) => {
      if (cmd === "set_workspace_part") calls.push(`kept ${(args as { part: { focus: number } }).part.focus}`);
      if (cmd === "answer_settle") calls.push("answered");
      return null;
    });
    const ws = new Workspace();
    const persister = new Persister(ws, async () => ({ focus }) as unknown as WindowPart);
    persister.start(60_000);
    // A tick of the clock is under way with the state of before.
    const running = persister.flush();
    focus = 1;
    await ws.saving.settleRequested(1);
    await running;
    expect(calls).toEqual(["kept 0", "kept 1", "answered"]);
    // One that does not come through keeps no window open.
    mockIPC((cmd) => {
      if (cmd === "set_workspace_part") return new Promise(() => {});
      if (cmd === "answer_settle") calls.push("answered anyway");
      return null;
    });
    focus = 2;
    await ws.saving.settleRequested(2);
    expect(calls.at(-1)).toBe("answered anyway");
    persister.stop();
  });

  it("stable_keys_are_asked_again_after_the_model_changed", async () => {
    mockWindows("main");
    let path = "old/a.ttl";
    mockIPC((cmd) => (cmd === "axiom_keys" ? [`${path}#hash`] : null));
    const keys = new AxiomKeys();
    expect(await keys.save(["r:3:86"], 4)).toEqual(["r|old/a.ttl#hash|"]);
    // The file was renamed: the document keeps its id, its stable key names the new path.
    path = "new/b.ttl";
    expect(await keys.save(["r:3:86"], 5)).toEqual(["r|new/b.ttl#hash|"]);
  });

  it("stable_keys_end_with_their_project", async () => {
    mockWindows("main");
    let path = "a/old.ttl";
    mockIPC((cmd) => (cmd === "axiom_keys" ? [`${path}#hash`] : cmd === "request_close" ? true : cmd === "close_project" ? 4 : null));
    const ws = new Workspace();
    ws.adopt(project());
    expect(await ws.session.axiomKeys.save(["r:3:86"], ws.revision)).toEqual(["r|a/old.ttl#hash|"]);
    await ws.close();
    // Another project at the same revision: its document 3 is another file.
    ws.adopt(project());
    path = "b/new.ttl";
    expect(await ws.session.axiomKeys.save(["r:3:86"], ws.revision)).toEqual(["r|b/new.ttl#hash|"]);
  });

  it("chosen_filters_end_with_their_project", async () => {
    mockIPC((cmd) => (cmd === "request_close" ? true : cmd === "close_project" ? 4 : null));
    const ws = new Workspace();
    ws.adopt(project());
    ws.taxonomyScope = { mode: "Chosen", chosen: [3] };
    ws.toolScopes = { classes: { mode: "Chosen", chosen: [5] } };
    await ws.close();
    expect(ws.taxonomyScope).toEqual({ mode: "All", chosen: [] });
    expect(ws.toolScopes).toEqual({});
  });

  it("a_late_restore_leaves_a_new_tab_with_the_same_id_alone", async () => {
    mockWindows("main");
    let release!: (value: AxiomIdDto[]) => void;
    const answer = new Promise<AxiomIdDto[]>((resolve) => (release = resolve));
    mockIPC((cmd) => (cmd === "find_axioms" ? answer : null));
    const ws = new Workspace();
    ws.adopt(project());
    const part = { tabs: [{ id: "same", target: { type: "Entity", iri: "http://e/Old" }, expanded: ["r|old.ttl#hash|"] }] } as unknown as WindowPart;
    const pending = restoreTabs(ws, part);
    ws.tabs = [{ ...ws.newTab({ type: "entity", iri: "http://e/New" }), id: "same" }];
    release([{ doc: 3, key: 86 }]);
    await pending;
    expect(ws.tabs[0].target).toEqual({ type: "entity", iri: "http://e/New" });
    expect([...ws.tabs[0].folding.expanded]).toEqual([]);
  });

  it("a_kept_group_shows_each_tab_once", () => {
    const groups = new EditorGroups();
    groups.restore({ root: { type: "group", id: "g1" }, groups: [{ id: "g1", tabs: ["a", "a"], active: "a" }], focused: "g1", pinned: [] }, new Set(["a"]));
    expect(groups.groups[0].tabs).toEqual(["a"]);
  });

  it("a_kept_split_shows_each_group_once", () => {
    const groups = new EditorGroups();
    groups.restore(
      {
        root: { type: "split", dir: "row", share: 0.5, a: { type: "group", id: "g1" }, b: { type: "group", id: "g1" } },
        groups: [{ id: "g1", tabs: ["a"], active: "a" }],
        focused: "g1",
        pinned: [],
      },
      new Set(["a"]),
    );
    expect(groups.root).toEqual({ type: "group", id: "g1" });
  });

  it("chosen_filters_are_taken_once_the_documents_are_known", async () => {
    mockWindows("main");
    mockIPC((cmd) =>
      cmd === "open_project" ? project() : cmd === "undo_state" ? { revision: 4, undo: null, redo: null, undo_len: 0, redo_len: 0 } : cmd === "find_axioms" ? [] : null,
    );
    const ws = new Workspace();
    const part = {
      tabs: [],
      taxonomy_scope: { mode: "Chosen", chosen: ["onto/a.ttl"] },
      axiom_scope: { mode: "Chosen", chosen: ["onto/a.ttl"] },
      tool_scopes: { classes: { mode: "Chosen", chosen: ["b.owl"] } },
    } as unknown as WindowPart;
    ws.saved = { before: async () => restoreLook(ws, null, part), after: () => restoreTabs(ws, part) };
    expect((await ws.open("C:\\p"))?.type).toBe("opened");
    expect(ws.taxonomyScope).toEqual({ mode: "Chosen", chosen: [3] });
    expect(ws.axiomScope).toEqual({ mode: "Chosen", chosen: [3] });
    expect(ws.toolScopes.classes).toEqual({ mode: "Chosen", chosen: [5] });
  });

  it("a_window_in_focus_mode_takes_the_kept_mode_of_the_next_project", async () => {
    core();
    const { ws, layout } = window();
    const part = await windowPart(ws, layout);
    if (!part) throw new Error("no part");
    expect(part.focus_mode).toBe(false);
    ws.focusMode = true;
    await restoreTabs(ws, part);
    expect(ws.focusMode).toBe(false);
  });

  it("what_a_window_showed_of_a_project_that_ended_meanwhile_is_not_kept", async () => {
    let answer: () => void = () => {};
    mockIPC((cmd) => (cmd === "axiom_keys" ? new Promise((resolve) => (answer = () => resolve([]))) : null));
    const { ws, layout } = window();
    let asked = false;
    const part = windowPart(ws, layout).finally(() => (asked = true));
    // The next project opens while the keys are asked for.
    ws.opening = true;
    while (!asked) {
      answer();
      await new Promise((resolve) => setTimeout(resolve, 0));
    }
    expect(await part).toBeNull();
  });
});
