import { mockIPC } from "@tauri-apps/api/mocks";
import { flushSync, tick } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import type { ErrorDto } from "../api/bindings";
import { CoreError } from "../api/core";
import MissingDeclarationsDialog from "./MissingDeclarations.svelte";
import { Workspace } from "./workspace.svelte";
import { cleanUp, mountTest, until } from "../../test/helpers";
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

function missing(iris: string[], token: number | null): CoreError {
  const error: ErrorDto = {
    diagnostics: [],
    code: "MissingDeclarations",
    message: foreign("Turtle needs declarations"),
    rejection: null,
    field: null,
    unsaved: null,
    path: null,
    declarations: { iris, token },
    disk: null,
  };
  return new CoreError(error);
}

function opened(): Workspace {
  const w = new Workspace();
  mountTest(MissingDeclarationsDialog, { target: document.body, props: { declarations: w.declarations } });
  flushSync();
  ws = w;
  return w;
}

function button(label: string): HTMLButtonElement {
  const found = [...document.querySelectorAll("button")].find((b) => b.textContent?.trim() === label);
  if (!found) throw new Error(`no button ${label}: ${document.body.textContent}`);
  return found;
}

function title(): string | null {
  return document.querySelector('[role="dialog"]')?.getAttribute("aria-label") ?? null;
}

describe("missing declarations", () => {
  it("a_new_declaration_question_starts_without_remembering", async () => {
    const calls: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd === "add_declarations") {
        calls.push(args);
        return { revision: 6, changed: [], created: [], renamed: [] };
      }
      return null;
    });
    const w = opened();
    w.report(missing(["http://e/first"], 7));
    flushSync();
    const checkbox = document.querySelector<HTMLInputElement>('input[type="checkbox"]');
    checkbox?.click();
    expect(checkbox?.checked).toBe(true);
    w.report(missing(["http://e/second"], 8));
    flushSync();
    expect(document.body.textContent).toContain("http://e/second");
    button("Add Declaration").click();
    await until(() => calls.length > 0);
    expect(calls).toEqual([{ token: 8, remember: false }]);
  });

  it("keeps_the_pending_question_when_remembering_fails", async () => {
    const calls: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd === "add_declarations") {
        calls.push(args);
        // As the bridge says that the user's settings could not be written: the core keeps the change.
        if (calls.length === 1) throw { code: "Io", message: foreign("Cannot write settings"), rejection: null, field: null, unsaved: null };
        return { revision: 6, changed: [], created: [], renamed: [] };
      }
      return null;
    });
    const w = opened();
    w.report(missing(["http://e/p"], 7));
    flushSync();
    document.querySelector<HTMLInputElement>('input[type="checkbox"]')?.click();
    button("Add Declaration").click();
    await until(() => w.notifications.list.some((n) => worded(n.text).includes("Cannot write settings")));
    expect(calls).toEqual([{ token: 7, remember: true }]);
    expect(w.declarations.question?.token).toBe(7);
    await w.declarations.add(false);
    expect(calls).toEqual([{ token: 7, remember: true }, { token: 7, remember: false }]);
    expect(w.declarations.question).toBeNull();
  });

  it("a_question_that_is_gone_is_not_asked_again", async () => {
    mockIPC((cmd) => {
      if (cmd === "add_declarations") {
        throw { code: "Invalid", message: foreign("The change waiting for a decision is gone"), rejection: null, field: null, unsaved: null };
      }
      return null;
    });
    const w = opened();
    w.report(missing(["http://e/p"], 7));
    flushSync();
    await w.declarations.add(true);
    expect(w.declarations.question).toBeNull();
  });

  it("a_question_that_came_meanwhile_stays_when_remembering_the_old_one_fails", async () => {
    let fail!: () => void;
    mockIPC((cmd) => {
      if (cmd === "add_declarations") {
        return new Promise((_, reject) => {
          fail = () => reject({ code: "Io", message: foreign("Cannot write settings"), rejection: null, field: null, unsaved: null });
        });
      }
      return null;
    });
    const w = opened();
    w.report(missing(["http://e/p"], 7));
    flushSync();
    const adding = w.declarations.add(true);
    await until(() => fail !== undefined);
    w.report(missing(["http://e/q"], 8));
    fail();
    await adding;
    expect(w.declarations.question?.token).toBe(8);
  });

  it("asks with the IRIs and adds them, remembering the decision", async () => {
    const calls: [string, unknown][] = [];
    mockIPC((cmd, args) => {
      calls.push([cmd, args]);
      if (cmd === "add_declarations") return { revision: 6, changed: [], created: [], renamed: [] };
      return null;
    });
    const w = opened();
    w.report(missing(["http://e/p", "http://e/d"], 7));
    flushSync();
    expect(title()).toBe("Add 2 Missing Declarations?");
    expect(document.body.textContent).toContain("http://e/p");
    expect(document.body.textContent).toContain("http://e/d");
    // It is a question, not an error notice.
    expect(w.notifications.list.length).toBe(0);
    const checkbox = document.querySelector<HTMLInputElement>('input[type="checkbox"]');
    expect(checkbox?.parentElement?.textContent?.trim()).toBe("Remember My Decision");
    checkbox?.click();
    button("Add Declarations").click();
    await until(() => calls.some(([cmd]) => cmd === "add_declarations"));
    expect(calls.find(([cmd]) => cmd === "add_declarations")?.[1]).toEqual({ token: 7, remember: true });
    await tick();
    expect(title()).toBeNull();
  });

  it("cancel drops the change without asking the core", async () => {
    const calls: string[] = [];
    mockIPC((cmd) => {
      calls.push(cmd);
      return null;
    });
    const w = opened();
    w.report(missing(["http://e/p"], 3));
    flushSync();
    expect(title()).toBe("Add Missing Declaration?");
    button("Cancel").click();
    await tick();
    expect(title()).toBeNull();
    expect(calls).not.toContain("add_declarations");
    expect(calls).toContain("discard_declarations");
  });

  it("an error without a waiting change is a notice", () => {
    mockIPC(() => null);
    const w = opened();
    w.report(missing(["http://e/p"], null));
    flushSync();
    expect(title()).toBeNull();
    expect(w.notifications.list.length).toBe(1);
  });
});
