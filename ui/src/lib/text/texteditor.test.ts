import { flushSync } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import TextEditor from "./TextEditor.svelte";
import type { Tab, Workspace } from "../shell/workspace.svelte";
import { cleanUp, mountTest, until } from "../../test/helpers";
import { reactive } from "../../test/state.svelte";

afterEach(() => cleanUp());

/** A workspace whose files arrive when the test lets them. */
function workspace() {
  const texts: Record<string, string> = {};
  const waiting: Record<string, (ok: boolean) => void> = {};
  const ws = {
    texts: {
      open: (path: string) => new Promise<boolean>((resolve) => (waiting[path] = resolve)),
      get: (path: string) => (path in texts ? { text: texts[path] } : undefined),
      edit: () => undefined,
    },
    keepOpen: () => undefined,
  } as unknown as Workspace;
  const arrive = (path: string, text: string) => {
    texts[path] = text;
    waiting[path]?.(true);
  };
  return { ws, arrive, waiting };
}

describe("text editor", () => {
  it("text_tab_shows_the_file_it_points_to_after_a_retarget_while_loading", async () => {
    const { ws, arrive, waiting } = workspace();
    const tab = reactive({ id: "preview", target: { type: "file", path: "a.md" }, preview: true }) as unknown as Tab;
    const target = document.createElement("div");
    document.body.append(target);
    mountTest(TextEditor, { target, props: { ws, tab } });
    flushSync();
    // The preview tab shows another file before the first one is there.
    (tab as { target: unknown }).target = { type: "file", path: "README.md" };
    flushSync();
    arrive("a.md", "a");
    await until(() => "README.md" in waiting);
    arrive("README.md", "# acme-mfg");
    await until(() => target.querySelector(".cm-content")?.textContent === "# acme-mfg");
    expect(target.querySelector(".wait")).toBeNull();
  });

  it("a_shown_text_and_then_a_file_that_cannot_open_ask_once_each", async () => {
    const { ws, arrive, waiting } = workspace();
    let asked = 0;
    const open = ws.texts.open;
    (ws.texts as { open: (path: string) => Promise<boolean> }).open = (path) => (asked++, open(path));
    const tab = reactive({ id: "preview", target: { type: "file", path: "a.md" }, preview: true }) as unknown as Tab;
    const target = document.createElement("div");
    document.body.append(target);
    mountTest(TextEditor, { target, props: { ws, tab } });
    flushSync();
    arrive("a.md", "a");
    await until(() => target.querySelector(".cm-content")?.textContent === "a");
    (tab as { target: unknown }).target = { type: "file", path: "b.bin" };
    flushSync();
    await until(() => "b.bin" in waiting);
    waiting["b.bin"](false);
    await until(() => target.querySelector('[role="alert"]') !== null);
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(asked).toBe(2);
  });

  it("a_text_tab_that_could_not_load_tries_again_when_pointed_at_the_same_file", async () => {
    const { ws, arrive, waiting } = workspace();
    const tab = reactive({ id: "preview", target: { type: "file", path: "a.md" }, preview: true }) as unknown as Tab;
    const target = document.createElement("div");
    document.body.append(target);
    mountTest(TextEditor, { target, props: { ws, tab } });
    flushSync();
    // The first read fails (the file was not there yet).
    waiting["a.md"](false);
    await until(() => target.querySelector('[role="alert"]') !== null);
    delete waiting["a.md"];
    // Chosen again: the same file, now there.
    (tab as { target: unknown }).target = { type: "file", path: "a.md" };
    flushSync();
    await until(() => "a.md" in waiting);
    arrive("a.md", "now");
    await until(() => target.querySelector(".cm-content")?.textContent === "now");
    expect(target.querySelector('[role="alert"]')).toBeNull();
  });
});
