import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { flushSync } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import type { AddSource, ExternalDrop, PathInfo, SkippedEntry } from "../api/bindings";
import { dragging } from "../drag/drag.svelte";
import { shownAt } from "../fixtures";
import { msg, worded } from "../i18n/i18n.svelte";
import { Workspace } from "./workspace.svelte";
import { editorItems, FileDrops, folderUnder } from "./filedrops.svelte";
import type { TabDrop } from "./tabdrop";
import { uiSettings } from "../settings.svelte";
import { cleanUp, uiSettingsOf, until } from "../../test/helpers";

afterEach(() =>
  cleanUp({
    afterUnmount: () => {
      dragging.item = null;
      dragging.target = null;
    },
  }),
);

const at = { x: 400, y: 300, screenX: 400, screenY: 300 };

function info(path: string, kind: PathInfo["kind"], relative: string | null, doc: number | null = null): PathInfo {
  return { path, name: path.split("/").pop() ?? path, kind, relative, doc };
}

/** The core and the app as the drops see them: what the paths are, the kept answer, what was copied. */
class Core {
  paths = new Map<string, PathInfo>();
  addable = true;
  /** The kept answer, as the windows follow it from the user's settings. */
  get kept(): ExternalDrop | null {
    return uiSettings.current?.externalDrop ?? null;
  }
  set kept(answer: ExternalDrop | null) {
    uiSettings.current = uiSettingsOf({ externalDrop: answer });
  }
  copied: { sources: AddSource[]; folder: string }[] = [];
  taken: string[] = [];
  skipped = new Map<string, SkippedEntry[]>();
  /** Copying fails. */
  failing = false;

  mock() {
    mockIPC(
      (cmd, args) => {
        const a = args as Record<string, unknown>;
        switch (cmd) {
          case "inspect_paths":
            return { addable: this.addable, paths: (a.paths as string[]).map((p) => this.paths.get(p) ?? info(p, "Other", null)) };
          case "change_ui_setting":
            this.kept = (a.change as { externalDrop: ExternalDrop | null }).externalDrop;
            return null;
          case "add_conflicts": {
            // As the core names them: after the last `/`, a backslash is part of a Unix name.
            const left = [...this.taken];
            return (a.sources as string[]).flatMap((path, source) => {
              const name = path.split("/").pop() ?? path;
              const at = left.indexOf(name);
              if (at < 0) return [];
              left.splice(at, 1);
              return [{ source, name, version: { hash: `h${source}` } }];
            });
          }
          case "add_files": {
            if (this.failing) throw new Error("disk full");
            const sources = a.sources as AddSource[];
            this.copied.push({ sources, folder: a.folder as string });
            return sources.map((s) => ({
              source: s.path,
              path: s.policy === "Skip" ? null : `copied/${s.path.split("/").pop()}`,
              skipped: this.skipped.get(s.path) ?? [],
            }));
          }
          case "read_file":
            return { path: a.path, text: "text", hash: "h" };
          case "request_close":
            return true;
          case "close_project":
            return 2;
          default:
            return null;
        }
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
  }
}

/** A workspace with two ontology tabs, whose editor area answers `target` for every point. */
function setup(core: Core, target: TabDrop | null = { type: "move", group: "g1", index: 1 }) {
  core.mock();
  const ws = new Workspace();
  ws.project = {
    revision: 1,
    root: "/p",
    documents: [0, 1].map((id) => ({ id, path: shownAt(`/p/o${id}.ttl`), key: `o${id}.ttl`, name: "", format: "Turtle", keeps_text: true, origin: { type: "Project" } })),
    current: 0,
    name: "p",
    has_settings: true,
  };
  ws.openTab({ type: "ontology", doc: 0 }, "o0", "Ontology");
  ws.openTab({ type: "ontology", doc: 1 }, "o1", "Ontology");
  const dropped: TabDrop[] = [];
  ws.editorDrop = {
    find: () => (target ? { value: target, label: "Open Here", preview: { x: 0, y: 0, w: 10, h: 10 } } : null),
    drop: (value) => dropped.push(value),
  };
  const projects: string[] = [];
  let element: Element | null = document.body;
  const drops = new FileDrops(ws, (path) => projects.push(path), () => element);
  return { ws, drops, projects, setElement: (e: Element | null) => (element = e) };
}

const keys = (ws: Workspace, group = ws.editors.focused) => (ws.editors.group(group)?.tabs ?? []).map((id) => ws.tab(id)?.key);

describe("files from the Explorer", () => {
  it("external_drop_asks_once_and_remembers", async () => {
    const core = new Core();
    core.paths.set("/far/a.ttl", info("/far/a.ttl", "Ontology", null));
    core.paths.set("/far/catalog-v001.xml", info("/far/catalog-v001.xml", "Catalog", null));
    core.paths.set("/far/notes.md", info("/far/notes.md", "Other", null));
    core.paths.set("copied/a.ttl", info("copied/a.ttl", "Ontology", "copied/a.ttl", 7));
    core.paths.set("copied/catalog-v001.xml", info("copied/catalog-v001.xml", "Catalog", "copied/catalog-v001.xml"));
    const { ws, drops, projects } = setup(core);
    // The UI decides by the core's answer only.
    expect(editorItems([...core.paths.values()].slice(0, 3)).map((i) => i.type)).toEqual(["external", "external", "tab"]);
    // One question for both ontology and catalog; Copy into Project with „Don't Ask Again“.
    const dropped = drops.drop(["/far/a.ttl", "/far/catalog-v001.xml"], at);
    await until(() => drops.external !== null);
    expect(drops.external).toEqual({ names: ["a.ttl", "catalog-v001.xml"], addable: true });
    drops.answerExternalQuestion("CopyIntoProject", true);
    await dropped;
    expect(core.kept).toBe("CopyIntoProject");
    expect(core.copied).toEqual([
      {
        sources: [
          { path: "/far/a.ttl", policy: "KeepBoth", confirmed: null },
          { path: "/far/catalog-v001.xml", policy: "KeepBoth", confirmed: null },
        ],
        folder: "",
      },
    ]);
    // The tabs open in their order where dropped: the loaded ontology, the catalog as text.
    expect(keys(ws)).toEqual(["doc:0", "doc:7", "file:copied/catalog-v001.xml", "doc:1"]);
    // Next time no question.
    core.copied = [];
    await drops.drop(["/far/a.ttl"], at);
    expect(drops.external).toBeNull();
    expect(core.copied.length).toBe(1);
    // A project of one file cannot take new files: the question comes again, without „Copy into Project“; Open as
    // Project opens the first one.
    core.addable = false;
    const again = drops.drop(["/far/a.ttl"], at);
    await until(() => drops.external !== null);
    expect(drops.external?.addable).toBe(false);
    drops.answerExternalQuestion("OpenAsProject", false);
    await again;
    expect(projects).toEqual(["/far/a.ttl"]);
    expect(core.kept).toBe("CopyIntoProject");
    // A taken name asks; Cancel copies nothing.
    core.addable = true;
    core.taken = ["a.ttl"];
    core.copied = [];
    const taken = drops.drop(["/far/a.ttl"], at);
    await until(() => drops.conflict !== null);
    expect(drops.conflict).toEqual({ name: "a.ttl", more: false });
    drops.answerConflictQuestion(null, false);
    await taken;
    expect(core.copied).toEqual([]);
  });

  it("external_drop_targets_gap_and_split", async () => {
    const core = new Core();
    core.paths.set("/p/a.txt", info("/p/a.txt", "Other", "a.txt"));
    core.paths.set("/p/b.txt", info("/p/b.txt", "Other", "b.txt"));
    core.paths.set("/p/o0.ttl", info("/p/o0.ttl", "Ontology", "o0.ttl", 0));
    // Over a gap of the bar: the preview of the editor area shows while dragging, the tabs open in the gap.
    const gap = setup(core, { type: "move", group: "g1", index: 1 });
    gap.drops.enter(["/p/a.txt", "/p/b.txt"], at);
    expect(dragging.item?.title).toBe("2 Files");
    expect(dragging.target?.label).toBe("Open Here");
    await gap.drops.drop(["/p/a.txt", "/p/b.txt"], at);
    expect(dragging.item).toBeNull();
    expect(keys(gap.ws)).toEqual(["doc:0", "file:a.txt", "file:b.txt", "doc:1"]);
    // At a side: a new group with the tabs; a loaded ontology of the project opens as itself.
    const split = setup(core, { type: "split", group: "g1", side: "right" });
    await split.drops.drop(["/p/a.txt", "/p/o0.ttl"], at);
    expect(split.ws.editors.groups.length).toBe(2);
    expect(keys(split.ws, "g2")).toEqual(["file:a.txt", "doc:0"]);
  });

  it("external_other_file_opens_text_tab_without_copy", async () => {
    const core = new Core();
    core.paths.set("C:/far/notes.md", info("C:/far/notes.md", "Other", null));
    core.paths.set("C:/far/pack", info("C:/far/pack", "Folder", null));
    const { ws, drops, projects } = setup(core);
    await drops.drop(["C:/far/notes.md"], at);
    // No question, no copy: a text tab with the absolute path.
    expect(drops.external).toBeNull();
    expect(core.copied).toEqual([]);
    expect(ws.tab(ws.active)?.target).toEqual({ type: "file", path: "C:/far/notes.md" });
    expect(ws.tab(ws.active)?.title).toBe("notes.md");
    // A folder opens as a project.
    await drops.drop(["C:/far/pack"], at);
    expect(projects).toEqual(["C:/far/pack"]);
  });

  it("drop_on_project_highlights_folder_under_pointer", async () => {
    const core = new Core();
    const { ws, drops, setElement } = setup(core);
    document.body.innerHTML = `
      <div data-tool="project">
        <div role="treeitem" id="root"><span>p</span></div>
        <div role="treeitem"><span data-file="imports" data-kind="Folder" id="folder">imports</span></div>
        <div role="treeitem"><span data-file="imports/bfo.owl" data-kind="Ontology" id="file">bfo.owl</span></div>
        <div id="free"></div>
      </div>
      <div id="editor"></div>`;
    const byId = (id: string) => document.getElementById(id);
    expect(folderUnder(byId("folder"))).toBe("imports");
    expect(folderUnder(byId("file"))).toBe("imports");
    expect(folderUnder(byId("free"))).toBe("");
    expect(folderUnder(byId("root"))).toBe("");
    expect(folderUnder(byId("editor"))).toBeNull();
    // While dragged over a file, its folder lights up; no editor preview.
    setElement(byId("file"));
    drops.enter(["/far/x.ttl"], at);
    expect(ws.dropFolder).toBe("imports");
    expect(dragging.item).toBeNull();
    setElement(byId("editor"));
    drops.over(at);
    expect(ws.dropFolder).toBeNull();
    expect(dragging.item).not.toBeNull();
    drops.leave();
    expect(dragging.item).toBeNull();
    // Dropped on the folder: copied there, folders with their content; the copied one is selected.
    const revealed: string[] = [];
    ws.reveal = (path) => revealed.push(path);
    setElement(byId("folder"));
    await drops.drop(["/far/x.ttl", "/far/pack"], at);
    expect(core.copied).toEqual([
      {
        sources: [
          { path: "/far/x.ttl", policy: "KeepBoth", confirmed: null },
          { path: "/far/pack", policy: "KeepBoth", confirmed: null },
        ],
        folder: "imports",
      },
    ]);
    expect(revealed).toEqual(["copied/x.ttl"]);
    expect(ws.dropFolder).toBeNull();
    // Two taken names: „Apply to All“ answers the second too.
    core.taken = ["x.ttl", "pack"];
    core.copied = [];
    const copying = drops.drop(["/far/x.ttl", "/far/pack"], at);
    await until(() => drops.conflict !== null);
    expect(drops.conflict).toEqual({ name: "x.ttl", more: true });
    drops.answerConflictQuestion("Replace", true);
    await copying;
    expect(core.copied[0].sources.map((s) => s.policy)).toEqual(["Replace", "Replace"]);
  });

  it("copy_reports_entries_not_copied", async () => {
    const core = new Core();
    core.skipped.set("/far/pack", [
      { path: "/far/pack/loop", reason: "FolderLink", detail: null },
      { path: "/far/pack/broken.txt", reason: "Unreadable", detail: msg("system-not-found") },
    ]);
    const { ws, drops, setElement } = setup(core);
    document.body.innerHTML = `
      <div data-tool="project">
        <div role="treeitem"><span data-file="imports" data-kind="Folder" id="folder">imports</span></div>
      </div>`;
    setElement(document.getElementById("folder"));
    await drops.drop(["/far/pack"], at);
    expect(ws.notifications.list.map((n) => [n.kind, worded(n.text)])).toEqual([
      ["warning", "Not Copied: loop (Link to a Folder), broken.txt (Unreadable: it does not exist)"],
    ]);
    // Nothing skipped: nothing to tell.
    core.skipped.clear();
    await drops.drop(["/far/pack"], at);
    expect(ws.notifications.list.length).toBe(1);
  });

  it("external_drop_ends_focus_mode", async () => {
    const core = new Core();
    core.paths.set("/p/a.txt", info("/p/a.txt", "Other", "a.txt"));
    const { ws, drops } = setup(core);
    ws.enterFocus();
    ws.select({ type: "entity", iri: "http://e/Machine" }, "Machine", "Class");
    flushSync();
    await drops.drop(["/p/a.txt"], at);
    // The focus mode ends: what it showed opens as a tab, the file as a new tab after it, in the focused group.
    expect(ws.focusMode).toBe(false);
    expect(keys(ws)).toEqual(["doc:0", "doc:1", "iri:http://e/Machine", "file:a.txt"]);
    expect(ws.tab(ws.active)?.key).toBe("file:a.txt");
  });
});

describe("drops one after another", () => {
  it("a_second_drop_waits_until_the_first_is_answered", async () => {
    const core = new Core();
    core.paths.set("/far/first.ttl", info("/far/first.ttl", "Ontology", null));
    core.paths.set("/far/second.ttl", info("/far/second.ttl", "Ontology", null));
    const { drops } = setup(core);
    let firstDone = false;
    const first = drops.drop(["/far/first.ttl"], at).then(() => (firstDone = true));
    await until(() => drops.external?.names[0] === "first.ttl");
    const second = drops.drop(["/far/second.ttl"], at);
    await new Promise((resolve) => setTimeout(resolve, 10));
    expect(drops.external?.names).toEqual(["first.ttl"]);
    drops.answerExternalQuestion(null, false);
    await first;
    expect(firstDone).toBe(true);
    await until(() => drops.external?.names[0] === "second.ttl");
    drops.answerExternalQuestion(null, false);
    await second;
    expect(drops.external).toBeNull();
  });

  it("the_question_of_a_drop_ends_with_its_project", async () => {
    const core = new Core();
    core.paths.set("/far/first.ttl", info("/far/first.ttl", "Ontology", null));
    const { ws, drops } = setup(core);
    const pending = drops.drop(["/far/first.ttl"], at);
    await until(() => drops.external !== null);
    // The project closes meanwhile: the question goes, nothing is copied into what comes next.
    await ws.close();
    await pending;
    expect(drops.external).toBeNull();
    expect(core.copied).toEqual([]);
  });

  it("a_drop_opens_in_the_order_of_the_dropped_files", async () => {
    const core = new Core();
    core.kept = "CopyIntoProject";
    core.paths.set("/far/first.ttl", info("/far/first.ttl", "Ontology", null));
    core.paths.set("/p/local.txt", info("/p/local.txt", "Other", "local.txt"));
    core.paths.set("copied/first.ttl", info("copied/first.ttl", "Ontology", "copied/first.ttl", 7));
    const { ws, drops } = setup(core);
    await drops.drop(["/far/first.ttl", "/p/local.txt"], at);
    expect(keys(ws)).toEqual(["doc:0", "doc:7", "file:local.txt", "doc:1"]);
  });

  it("cancel_of_the_question_still_opens_the_files_of_the_project", async () => {
    const core = new Core();
    core.paths.set("/far/first.ttl", info("/far/first.ttl", "Ontology", null));
    core.paths.set("/p/local.txt", info("/p/local.txt", "Other", "local.txt"));
    const { ws, drops } = setup(core);
    const dropped = drops.drop(["/far/first.ttl", "/p/local.txt"], at);
    await until(() => drops.external !== null);
    drops.answerExternalQuestion(null, false);
    await dropped;
    expect(keys(ws)).toEqual(["doc:0", "file:local.txt", "doc:1"]);
  });

  it("a_failing_copy_still_opens_the_files_of_the_project", async () => {
    const core = new Core();
    core.kept = "CopyIntoProject";
    core.failing = true;
    core.paths.set("/far/first.ttl", info("/far/first.ttl", "Ontology", null));
    core.paths.set("/p/local.txt", info("/p/local.txt", "Other", "local.txt"));
    const { ws, drops } = setup(core);
    await drops.drop(["/far/first.ttl", "/p/local.txt"], at);
    expect(keys(ws)).toEqual(["doc:0", "file:local.txt", "doc:1"]);
    expect(ws.notifications.list.some((n) => worded(n.text).includes("disk full"))).toBe(true);
  });

  it("does_not_open_a_dropped_folder_after_the_project_closed", async () => {
    const core = new Core();
    core.paths.set("/far/pack", info("/far/pack", "Folder", null));
    const { ws, drops, projects } = setup(core);
    let release!: (opened: boolean) => void;
    const opening = new Promise<boolean>((resolve) => { release = resolve; });
    let started = false;
    ws.texts.open = () => {
      started = true;
      return opening;
    };
    const pending = drops.drop(["/far/file.txt", "/far/pack"], at);
    await until(() => started);
    await ws.close();
    release(true);
    await pending;
    expect(projects).toEqual([]);
  });

  it("opens_a_dropped_folder_after_the_files_while_the_project_stays", async () => {
    const core = new Core();
    core.paths.set("/far/pack", info("/far/pack", "Folder", null));
    const { ws, drops, projects } = setup(core);
    ws.texts.open = async () => true;
    await drops.drop(["/far/file.txt", "/far/pack"], at);
    expect(projects).toEqual(["/far/pack"]);
  });

  it("keeps_skip_for_a_unix_name_containing_a_backslash", async () => {
    const core = new Core();
    core.kept = "CopyIntoProject";
    const name = "a\\b.ttl";
    const path = `/far/${name}`;
    core.taken = [name];
    core.paths.set(path, info(path, "Ontology", null));
    const { drops } = setup(core);
    const pending = drops.drop([path], at);
    await until(() => drops.conflict?.name === name);
    drops.answerConflictQuestion("Skip", false);
    await pending;
    expect(core.copied[0].sources).toEqual([{ path, policy: "Skip", confirmed: { hash: "h0" } }]);
  });

  it("keeps_each_copy_decision_for_sources_with_the_same_name", async () => {
    const core = new Core();
    core.kept = "CopyIntoProject";
    core.taken = ["a.ttl", "a.ttl"];
    const paths = ["/one/a.ttl", "/two/a.ttl"];
    for (const path of paths) core.paths.set(path, info(path, "Ontology", null));
    const { drops } = setup(core);
    const pending = drops.drop(paths, at);
    await until(() => drops.conflict?.more === true);
    drops.answerConflictQuestion("Skip", false);
    await until(() => drops.conflict?.more === false);
    drops.answerConflictQuestion("Replace", false);
    await pending;
    expect(core.copied[0].sources).toEqual([
      { path: paths[0], policy: "Skip", confirmed: { hash: "h0" } },
      { path: paths[1], policy: "Replace", confirmed: { hash: "h1" } },
    ]);
  });

  it("the_question_about_a_taken_name_ends_with_its_project", async () => {
    const core = new Core();
    core.kept = "CopyIntoProject";
    core.taken = ["first.ttl"];
    core.paths.set("/far/first.ttl", info("/far/first.ttl", "Ontology", null));
    const { ws, drops } = setup(core);
    const pending = drops.drop(["/far/first.ttl"], at);
    await until(() => drops.conflict !== null);
    await ws.close();
    await pending;
    expect(drops.conflict).toBeNull();
    expect(core.copied).toEqual([]);
  });

  it("letting_go_of_the_drops_answers_the_open_question_and_the_next_drop_runs", async () => {
    const core = new Core();
    core.paths.set("/far/first.ttl", info("/far/first.ttl", "Ontology", null));
    core.paths.set("/far/second.ttl", info("/far/second.ttl", "Ontology", null));
    const { drops } = setup(core);
    const first = drops.drop(["/far/first.ttl"], at);
    await until(() => drops.external !== null);
    drops.dispose();
    await first;
    expect(drops.external).toBeNull();
    const second = drops.drop(["/far/second.ttl"], at);
    await until(() => drops.external?.names[0] === "second.ttl");
    drops.answerExternalQuestion(null, false);
    await second;
  });
});
