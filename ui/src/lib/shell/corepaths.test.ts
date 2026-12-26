// Which document a file is, and which open files lie in a deleted folder, the core says: the window compares no
// paths itself.

import { shownAt } from "../fixtures";
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { afterEach, describe, expect, it, vi } from "vitest";
import { CoreError } from "../api/core";
import { openFile } from "../popup/links";
import { Workspace } from "./workspace.svelte";
import { cleanUp } from "../../test/helpers";
import { foreign, worded } from "../i18n/i18n.svelte";

let ws: Workspace | null = null;
afterEach(() =>
  cleanUp({
    afterUnmount: () => {
      ws?.stop();
      ws = null;
    },
  }),
);

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((yes) => (resolve = yes));
  return { resolve, promise };
}

function workspace(handler: (cmd: string, args: Record<string, unknown>) => unknown): Workspace {
  mockIPC((cmd, args) => handler(cmd, (args ?? {}) as Record<string, unknown>) ?? null);
  mockWindows("main");
  const w = new Workspace();
  ws = w;
  // Two documents whose paths differ in case only: which one a path is, only the file system can say.
  w.project = {
    root: "/p",
    name: "p",
    has_settings: false,
    revision: 4,
    current: 1,
    documents: [
      { id: 1, path: shownAt("/p/A.ttl"), key: "A.ttl", name: "A", format: "Turtle", keeps_text: true, origin: { type: "Project" } },
      { id: 2, path: shownAt("/p/a.ttl"), key: "a.ttl", name: "a", format: "Turtle", keeps_text: true, origin: { type: "Project" } },
    ],
  };
  w.current = 1;
  return w;
}

describe("files by the core's rule of places", () => {
  it("a_file_opens_as_the_document_the_core_names", async () => {
    const asked: string[] = [];
    const w = workspace((cmd, args) => {
      if (cmd === "file_target") {
        asked.push(args.path as string);
        return { type: "Document", doc: 2 };
      }
      return null;
    });
    await openFile(w, "/p/a.ttl");
    expect(asked).toEqual(["/p/a.ttl"]);
    expect(w.tabs.map((t) => t.target)).toEqual([{ type: "ontology", doc: 2 }]);
  });

  it("any_other_file_opens_as_text_by_the_path_the_core_gives", async () => {
    const opened: string[] = [];
    const w = workspace((cmd, args) => {
      if (cmd === "file_target") return { type: "Text", path: "docs/\u{1F600}.md" };
      if (cmd === "read_file") {
        opened.push(args.path as string);
        return { path: args.path, text: "x", hash: "h" };
      }
      return null;
    });
    await openFile(w, "/p/docs/\u{1F600}.md");
    expect(opened).toEqual(["docs/\u{1F600}.md"]);
  });

  it("an_answer_after_the_project_left_opens_nothing", async () => {
    const answer = deferred<unknown>();
    const w = workspace((cmd) => (cmd === "file_target" ? answer.promise : null));
    const opening = openFile(w, "/p/a.ttl");
    w.session.end();
    answer.resolve({ type: "Document", doc: 2 });
    await opening;
    expect(w.tabs).toEqual([]);
  });

  it("deleted_folders_close_the_text_tabs_the_core_places_in_them", async () => {
    let asked: { paths: string[]; roots: string[] } | null = null;
    const w = workspace((cmd, args) => {
      if (cmd === "paths_below") {
        asked = { paths: args.paths as string[], roots: args.roots as string[] };
        // As the core: SUB is the same folder as sub on this volume; subway is not in it.
        return asked.paths.map((p) => p.startsWith("SUB/") || p.startsWith("sub/"));
      }
      return null;
    });
    w.openTab({ type: "file", path: "SUB/x.md" }, "x.md", "File");
    w.openTab({ type: "file", path: "subway/y.md" }, "y.md", "File");
    w.openTab({ type: "ontology", doc: 1 }, "A", "Ontology");
    await w.forgetFiles(["sub"]);
    expect(asked).toEqual({ paths: ["SUB/x.md", "subway/y.md"], roots: ["sub"] });
    expect(w.tabs.map((t) => t.target)).toEqual([{ type: "file", path: "subway/y.md" }, { type: "ontology", doc: 1 }]);
  });

  it("an_answer_about_deleted_files_after_the_project_left_closes_nothing", async () => {
    const answer = deferred<boolean[]>();
    const w = workspace((cmd) => (cmd === "paths_below" ? answer.promise : null));
    w.openTab({ type: "file", path: "sub/x.md" }, "x.md", "File");
    const closed = vi.spyOn(w, "closeTab");
    const forgetting = w.forgetFiles(["sub"]);
    w.session.end();
    answer.resolve([true]);
    await forgetting;
    expect(closed).not.toHaveBeenCalled();
  });

  it("an_error_about_a_file_offers_the_document_and_place_the_core_names", async () => {
    let asked: unknown[] = [];
    const w = workspace((cmd, args) => {
      if (cmd === "file_target") return { type: "Document", doc: 2 };
      if (cmd === "paths_below") {
        asked = [args.paths, args.roots];
        return [false];
      }
      return null;
    });
    const shown: string[] = [];
    w.shell = {
      maximized: () => false,
      toggleMaximized: () => {},
      selectInProject: () => {},
      selectFileInProject: (path) => void shown.push(path),
      selectInEntities: () => {},
    };
    w.report(new CoreError({ diagnostics: [], code: "SyntaxError", message: foreign("bad"), rejection: null, field: null, unsaved: null, path: "/p/a.ttl", declarations: null, disk: null }));
    const error = w.notifications.balloons[0];
    await vi.waitFor(() => expect(error.actions.map((a) => worded(a.label))).toEqual(["Open", "Copy"]));
    expect(asked).toEqual([["/p/a.ttl"], ["/p"]]);
    error.actions[0].run();
    expect(w.tabs.map((t) => t.target)).toEqual([{ type: "ontology", doc: 2 }]);
  });

  it("the_same_error_twice_offers_each_fix_once", async () => {
    const w = workspace((cmd) => (cmd === "file_target" ? { type: "Document", doc: 2 } : cmd === "paths_below" ? [false] : null));
    const error = () => new CoreError({ diagnostics: [], code: "SyntaxError", message: foreign("bad"), rejection: null, field: null, unsaved: null, path: "/p/a.ttl", declarations: null, disk: null });
    w.report(error());
    w.report(error());
    const shown = w.notifications.balloons[0];
    expect(w.notifications.balloons).toHaveLength(1);
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(shown.actions.map((a) => worded(a.label))).toEqual(["Open", "Copy"]);
  });

  it("the_fixes_of_an_error_after_the_project_left_add_nothing", async () => {
    const answer = deferred<unknown>();
    const w = workspace((cmd) => (cmd === "file_target" ? answer.promise : cmd === "paths_below" ? [true] : null));
    w.report(new CoreError({ diagnostics: [], code: "SyntaxError", message: foreign("bad"), rejection: null, field: null, unsaved: null, path: "/p/a.ttl", declarations: null, disk: null }));
    const error = w.notifications.balloons[0];
    w.session.end();
    answer.resolve({ type: "Document", doc: 2 });
    await new Promise((resolve) => setTimeout(resolve, 10));
    expect(error.actions.map((a) => worded(a.label))).toEqual(["Copy"]);
  });

  it("nothing_open_asks_nothing", async () => {
    const calls: string[] = [];
    const w = workspace((cmd) => {
      calls.push(cmd);
      return null;
    });
    await w.forgetFiles(["sub"]);
    expect(calls).not.toContain("paths_below");
  });
});
