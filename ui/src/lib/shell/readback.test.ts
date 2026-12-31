import { mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, describe, expect, it } from "vitest";
import type { Diagnostic, ErrorDto } from "../api/bindings";
import { foreign, worded } from "../i18n/i18n.svelte";
import { CoreError } from "../api/core";
import { Workspace } from "./workspace.svelte";
import { cleanUp, until } from "../../test/helpers";

let ws: Workspace | null = null;

afterEach(() =>
  cleanUp({
    afterUnmount: () => {
      ws?.stop();
      ws = null;
    },
  }),
);

const location = { file: "/p/t.ttl", line: 1, column: 1, range: null, doc: 3, axiom: null, anchor: null, view: null };

function refused(token: number): CoreError {
  const diagnostic: Diagnostic = {
    id: "r1",
    rule: "command.invalid",
    severity: "Error",
    locations: [location],
    message: foreign("The command was rejected"),
    detail: null,
    related: [],
    fixes: [
      { title: foreign("Keep What RDF Reads"), kind: { type: "AcceptReadBack", token }, key: "keep", name: "keep" },
      { title: foreign("Go to Command Target"), kind: { type: "Navigate", location }, key: "go", name: "go" },
    ],
    suppressible: false,
  };
  const error: ErrorDto = {
    diagnostics: [diagnostic],
    code: "Rejected",
    message: foreign("RDF cannot hold these axioms as they are"),
    rejection: null,
    field: null,
    unsaved: null,
    path: null,
    declarations: null,
    disk: null,
  };
  return new CoreError(error);
}

describe("a change RDF reads back differently", () => {
  it("rejection_offers_to_keep_what_rdf_reads", async () => {
    const calls: [string, unknown][] = [];
    mockIPC((cmd, args) => {
      calls.push([cmd, args]);
      if (cmd === "accept_read_back") return { revision: 6, changed: [], created: [], renamed: [] };
      if (cmd === "undo_state") return { revision: 6, undo: foreign("Move"), redo: null, undo_len: 1, redo_len: 0 };
      return null;
    });
    const w = new Workspace();
    ws = w;
    w.report(refused(9));
    const shown = w.notifications.list[0];
    expect(shown?.kind).toBe("error");
    expect(shown?.actions.map((a) => worded(a.label))).toEqual(["Keep What RDF Reads", "Go to Command Target", "Show", "Copy"]);
    shown?.actions[0]?.run();
    await until(() => calls.some(([cmd]) => cmd === "accept_read_back"));
    expect(calls.find(([cmd]) => cmd === "accept_read_back")?.[1]).toEqual({ token: 9 });
  });
});
