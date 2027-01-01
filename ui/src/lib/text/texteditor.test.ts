import { flushSync } from "svelte";
import { mockIPC } from "@tauri-apps/api/mocks";
import { EditorView } from "@codemirror/view";
import { redo, undo } from "@codemirror/commands";
import { afterEach, describe, expect, it } from "vitest";
import { foreign } from "../i18n/i18n.svelte";
import TextEditor from "./TextEditor.svelte";
import { setPopupContext } from "../popup/side.svelte";
import type { Tab, Workspace } from "../shell/workspace.svelte";
import { cleanUp, mountTest, pressAt, stubRangeLayout, until } from "../../test/helpers";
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
  it("a_text_file_shows_the_problems_it_was_opened_for", async () => {
    stubRangeLayout();
    const file = reactive({ text: "header\r\nWrong name", hash: "saved", edited: false });
    const tab = reactive({ id: "t", target: { type: "file", path: "catalog.xml" }, preview: false }) as unknown as Tab;
    const asked: string[][] = [];
    const ws = {
      texts: { open: async () => true, get: () => file },
      steppers: new Map(),
      onDiagnostics: () => () => {},
      openTool: () => {},
      showCountedProblems: (ids: string[]) => void asked.push(ids),
    } as unknown as Workspace;
    const listed = { id: "catalog", rule: "r", severity: "Error", locations: [], message: foreign("Wrong Name"), detail: null, related: [], fixes: [], suppressible: true };
    mockIPC((cmd) => cmd === "diagnostics_by_id" ? [listed] : cmd === "text_problems" ? {
      hash: "saved", revision: 1, partial: false,
      problems: [
        { id: "catalog", rule: "project.catalog-iri-mismatch", severity: "Error", line: 2, range: { from: 7, to: 12 } },
        { id: "catalog", rule: "project.catalog-iri-mismatch", severity: "Error", line: 2, range: { from: 13, to: 17 } },
        { id: "warning", rule: "project.catalog-repeated", severity: "Warning", line: 1, range: null },
      ],
    } : []);
    const pinned: string[] = [];
    const editor = ((anchor: never, props: never) => {
      setPopupContext({ revision: () => 0, tagClass: () => "", showAt: () => undefined, pin: (el) => void pinned.push(el.textContent ?? "") });
      return (TextEditor as unknown as (anchor: never, props: never) => object)(anchor, props);
    }) as unknown as typeof TextEditor;
    mountTest(editor, { target: document.body, props: { ws, tab }, context: new Map() });
    await until(() => document.querySelector(".cm-editor") !== null);
    await until(() => document.querySelector(".pp .e") !== null);
    expect(document.querySelector('[data-problems="catalog"]')?.textContent).toBe("Wrong");
    expect(document.querySelector('[data-problems="warning"]')?.textContent).toBe("header");
    expect(document.querySelector(".pp .e")?.textContent?.trim()).toBe("1");
    await until(() => document.querySelectorAll(".ovs-mark").length === 3);
    // The pill leads to the Problems window, an entry of its list to the place.
    document.querySelector<HTMLButtonElement>(".pp .pill")?.click();
    expect(asked).toEqual([["catalog", "warning"]]);
    document.querySelector(".pp .wrap")?.dispatchEvent(new Event("pointerenter"));
    await until(() => document.querySelector(".pop .item") !== null);
    document.querySelector<HTMLButtonElement>(".pop .item")?.click();
    const view = EditorView.findFromDOM(document.querySelector(".cm-editor") as HTMLElement);
    expect(view?.state.selection.main).toMatchObject({ from: 7, to: 12 });
    await until(() => pinned.length === 1);
    expect(pinned).toEqual(["Wrong"]);
    ws.steppers.get("t")?.(true);
    await until(() => pinned.length === 2);
    expect(pinned).toEqual(["Wrong", "name"]);
    pressAt(view!.contentDOM, { key: "Enter", code: "Enter", altKey: true });
    expect(pinned).toEqual(["Wrong", "name", "name"]);
    file.edited = true;
    await until(() => document.querySelector("[data-problems]") === null);
    expect(document.querySelector(".pp")).toBeNull();
    await until(() => document.querySelector(".ovs-mark") === null);
  });

  it("a_right_click_on_a_problem_opens_its_menu", async () => {
    stubRangeLayout();
    const tab = reactive({ id: "t", target: { type: "file", path: "catalog.xml" }, preview: false }) as unknown as Tab;
    const session = { alive: true };
    const ws = {
      session,
      project: null,
      texts: { open: async () => true, get: () => ({ text: "header\nWrong", hash: "saved" }) },
      steppers: new Map(),
      onDiagnostics: () => () => {},
    } as unknown as Workspace;
    const listed = {
      id: "catalog", rule: "r", severity: "Error", locations: [], message: foreign("Wrong Name"), detail: null, related: [], suppressible: true,
      fixes: [{ title: foreign("Rename It"), kind: { type: "Change", components: 1 }, key: "k" }],
    };
    mockIPC((cmd) => cmd === "diagnostics_by_id" ? [listed] : cmd === "text_problems" ? {
      hash: "saved", revision: 1, partial: false,
      problems: [{ id: "catalog", rule: "r", severity: "Error", line: 2, range: { from: 7, to: 12 } }],
    } : null);
    mountTest(TextEditor, { target: document.body, props: { ws, tab } });
    await until(() => document.querySelector("[data-problems]") !== null);
    const press = (at: string) => {
      const event = new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 10, clientY: 10 });
      document.querySelector(at)!.dispatchEvent(event);
      return event.defaultPrevented;
    };
    expect(press(".cm-line")).toBe(false);
    expect(press("[data-problems]")).toBe(true);
    await until(() => document.querySelector(".menu-pop") !== null);
    const menu = document.querySelector(".menu-pop")!.textContent;
    expect(menu).toContain("Rename It");
    expect(menu).toContain("Copy Message");
    // The text itself shows it.
    expect(menu).not.toContain("Go to Source");
  });

  it("a_shorter_saved_file_drops_jump_targets_before_the_next_answer", async () => {
    stubRangeLayout();
    const file = reactive({ text: "header\nWrong", hash: "saved" });
    const tab = reactive({ id: "t", target: { type: "file", path: "catalog.xml" } }) as unknown as Tab;
    const ws = {
      texts: { open: async () => true, get: () => file },
      steppers: new Map(),
    } as unknown as Workspace;
    mockIPC((cmd) => cmd !== "text_problems" ? [] : file.hash !== "saved" ? new Promise(() => {}) : {
      hash: "saved", revision: 1, partial: false,
      problems: [{ id: "catalog", rule: "project.catalog-iri-mismatch", severity: "Error", line: 2, range: { from: 7, to: 12 } }],
    });
    mountTest(TextEditor, { target: document.body, props: { ws, tab } });
    await until(() => document.querySelector(".pp .e") !== null);
    file.text = "x";
    file.hash = "short";
    flushSync();
    expect(() => ws.steppers.get("t")?.(true)).not.toThrow();
    expect(document.querySelector(".pp")).toBeNull();
  });

  it("the_pill_comes_and_goes_over_the_text_and_keeps_no_room", async () => {
    stubRangeLayout();
    const file = reactive({ text: "Wrong", hash: "saved" });
    const tab = reactive({ id: "t", target: { type: "file", path: "catalog.xml" } }) as unknown as Tab;
    const ws = { texts: { open: async () => true, get: () => file }, steppers: new Map() } as unknown as Workspace;
    mockIPC((cmd) => cmd !== "text_problems" ? [] : file.hash !== "saved" ? new Promise(() => {}) : {
      hash: "saved", revision: 1, partial: false,
      problems: [{ id: "catalog", rule: "project.catalog-iri-mismatch", severity: "Error", line: 1, range: null }],
    });
    mountTest(TextEditor, { target: document.body, props: { ws, tab } });
    await until(() => document.querySelector(".pp .e") !== null);
    const parts = () => [...document.querySelector(".text")!.children].map((part) => part.classList[0]);
    expect(parts()).toEqual(["body"]);
    expect(document.querySelector(".text > .body > .over .pp")).not.toBeNull();
    file.text = "Wrong again";
    file.hash = "typed";
    flushSync();
    expect(document.querySelector(".pp")).toBeNull();
    expect(parts()).toEqual(["body"]);
    expect(document.querySelector(".over")).toBeNull();
  });

  it("an_empty_catalog_pins_its_problem_to_the_empty_line", async () => {
    stubRangeLayout();
    const tab = reactive({ id: "t", target: { type: "file", path: "catalog.xml" }, preview: false }) as unknown as Tab;
    const ws = {
      texts: { open: async () => true, get: () => ({ text: "", hash: "saved" }) },
      steppers: new Map(),
      onDiagnostics: () => () => {},
    } as unknown as Workspace;
    mockIPC((cmd) => cmd === "text_problems" ? {
      hash: "saved", revision: 1, partial: false,
      problems: [{ id: "empty", rule: "project.catalog-xml", severity: "Error", line: 1, range: null }],
    } : []);
    const pinned: string[] = [];
    const editor = ((anchor: never, props: never) => {
      setPopupContext({ revision: () => 0, tagClass: () => "", showAt: () => undefined, pin: (el, ids) => { if (ids && el.matches(".cm-line")) pinned.push(...ids); } });
      return (TextEditor as unknown as (anchor: never, props: never) => object)(anchor, props);
    }) as unknown as typeof TextEditor;
    mountTest(editor, { target: document.body, props: { ws, tab }, context: new Map() });
    await until(() => document.querySelector(".pp .e") !== null);
    ws.steppers.get("t")?.(true);
    await until(() => pinned.length === 1);
    expect(pinned).toEqual(["empty"]);
    pressAt(document.querySelector<HTMLElement>(".cm-content")!, { key: "Enter", code: "Enter", altKey: true });
    expect(pinned).toEqual(["empty", "empty"]);
  });

  it("a_late_problem_answer_cannot_mark_another_file_with_identical_text", async () => {
    const tab = reactive({ id: "t", target: { type: "file", path: "one.xml" }, preview: true }) as unknown as Tab;
    const ws = {
      texts: { open: async () => true, get: () => ({ text: "same", hash: "same" }) },
      steppers: new Map(),
      onDiagnostics: () => () => {},
    } as unknown as Workspace;
    const answers = new Map<string, () => void>();
    mockIPC((cmd, args) => {
      if (cmd !== "text_problems") return null;
      const { path } = args as { path: string };
      return new Promise((resolve) => answers.set(path, () => resolve({
        hash: "same", revision: 1, partial: false,
        problems: [{ id: path, severity: "Error", rule: "project.catalog-repeated", line: 1, range: null }],
      })));
    });
    mountTest(TextEditor, { target: document.body, props: { ws, tab } });
    await until(() => answers.has("one.xml"));
    tab.target = { type: "file", path: "two.xml" };
    await until(() => answers.has("two.xml"));
    answers.get("two.xml")!();
    await until(() => document.querySelector('[data-problems="two.xml"]') !== null);
    answers.get("one.xml")!();
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(document.querySelector("[data-problems]")?.getAttribute("data-problems")).toBe("two.xml");
  });

  it("markdown_files_are_highlighted_and_other_texts_stay_plain", async () => {
    const text = "# Title\n\nSee **bold** and `code` at [home](https://example.org).\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n<b>raw</b>\n";
    const colored = async (path: string) => {
      const { ws, arrive } = workspace();
      const tab = reactive({ id: "t", target: { type: "file", path }, preview: false }) as unknown as Tab;
      const target = document.createElement("div");
      document.body.append(target);
      mountTest(TextEditor, { target, props: { ws, tab } });
      flushSync();
      arrive(path, text);
      await until(() => target.querySelector(".cm-editor") !== null);
      const of = (cls: string) => [...target.querySelectorAll(`.cm-line .${cls}`)].map((it) => it.textContent);
      return { head: of("cm-heading"), strong: of("cm-strong"), code: of("cm-str"), iri: of("cm-iri"), marks: of("cm-punct") };
    };
    for (const path of ["notes.md", "docs/README.MD", "a.Markdown"]) {
      const found = await colored(path);
      expect(found.head.join(""), path).toBe("# Title| a | b |");
      expect(found.strong.join(""), path).toContain("bold");
      expect(found.code.join(""), path).toBe("`code`");
      expect(found.iri, path).toEqual(["https://example.org"]);
      expect(found.marks.join(""), path).toContain("|---|---|");
    }
    for (const path of ["notes.txt", "md", "notes.md.bak"]) {
      const found = await colored(path);
      expect(Object.values(found).flat(), path).toEqual([]);
    }
  });

  it("deep_or_large_markdown_stays_editable_without_parsing_and_undo_restores_color", async () => {
    stubRangeLayout();
    const { ws, arrive } = workspace();
    const tab = reactive({ id: "t", target: { type: "file", path: "a.md" }, preview: false }) as unknown as Tab;
    mountTest(TextEditor, { target: document.body, props: { ws, tab } });
    flushSync();
    arrive("a.md", "# Title\n\n" + ">".repeat(1500));
    await until(() => document.querySelector(".cm-editor") !== null);
    const view = EditorView.findFromDOM(document.querySelector(".cm-editor")!)!;
    const colored = () => view.contentDOM.dataset.language === "markdown";
    expect(colored()).toBe(false);
    view.dispatch({ changes: { from: 7, to: view.state.doc.length } });
    expect(colored()).toBe(true);
    for (const paste of [
      "- ".repeat(20_000), "![ ".repeat(20_000) + "](a)".repeat(20_000),
      "*a\n".repeat(20_000) + "b*\n".repeat(20_000), "x".repeat(512 * 1024),
    ]) {
      view.dispatch({ changes: { from: 7, insert: "\n\n" + paste }, userEvent: "input.paste" });
      expect(colored()).toBe(false);
      expect(undo(view)).toBe(true);
      expect(view.state.doc.toString()).toBe("# Title");
      expect(colored()).toBe(true);
    }
    view.dispatch({ changes: { from: 7, insert: "\n\n**bold** and *italic*".repeat(300) } });
    expect(view.dom.querySelector(".cm-strong")?.textContent).toContain("bold");
  });

  it("crlf_text_file_keeps_its_line_breaks", async () => {
    const { ws, arrive } = workspace();
    const edited: string[] = [];
    (ws.texts as { edit: (path: string, text: string) => void }).edit = (_path, text) => edited.push(text);
    const tab = reactive({ id: "t", target: { type: "file", path: "a.txt" }, preview: false }) as unknown as Tab;
    const target = document.createElement("div");
    document.body.append(target);
    mountTest(TextEditor, { target, props: { ws, tab } });
    flushSync();
    // Mixed: the first line break is CRLF, so new lines take it; the lone LF stays.
    arrive("a.txt", "a\r\nb\nc");
    await until(() => target.querySelector(".cm-editor") !== null);
    const view = EditorView.findFromDOM(target.querySelector(".cm-editor") as HTMLElement);
    if (!view) throw new Error("no editor");
    view.dispatch({ changes: { from: view.state.doc.length, insert: "\nd" }, userEvent: "input" });
    view.dispatch({ changes: { from: 0, to: 1, insert: "A" }, userEvent: "input" });
    expect(edited).toEqual(["a\r\nb\nc\r\nd", "A\r\nb\nc\r\nd"]);
  });

  it("undo_restores_the_original_break_in_a_mixed_file", async () => {
    const { ws, arrive } = workspace();
    const edited: string[] = [];
    (ws.texts as { edit: (path: string, text: string) => void }).edit = (_path, text) => edited.push(text);
    const tab = reactive({ id: "t", target: { type: "file", path: "a.txt" }, preview: false }) as unknown as Tab;
    mountTest(TextEditor, { target: document.body, props: { ws, tab } });
    flushSync();
    const original = "a\r\nb\nc";
    arrive("a.txt", original);
    await until(() => document.querySelector(".cm-editor") !== null);
    const view = EditorView.findFromDOM(document.querySelector(".cm-editor") as HTMLElement);
    if (!view) throw new Error("no editor");
    view.dispatch({ changes: { from: 3, to: 4, insert: "" }, userEvent: "delete" });
    expect(edited.at(-1)).toBe("a\r\nbc");
    expect(undo(view)).toBe(true);
    expect(view.state.doc.toString()).toBe("a\nb\nc");
    expect(edited.at(-1)).toBe(original);
  });

  /** An editor of `a.txt` with `text`, whose buffer holds what the editor makes of it. */
  async function opened(text: string) {
    const texts = reactive<Record<string, string>>({ "a.txt": text });
    const ws = {
      texts: {
        open: async (path: string) => path in texts,
        get: (path: string) => (path in texts ? { text: texts[path] } : undefined),
        edit: (path: string, now: string) => (texts[path] = now),
      },
      keepOpen: () => undefined,
    } as unknown as Workspace;
    const open = async () => {
      const target = document.createElement("div");
      document.body.append(target);
      const tab = reactive({ id: "t", target: { type: "file", path: "a.txt" }, preview: false }) as unknown as Tab;
      mountTest(TextEditor, { target, props: { ws, tab } });
      await until(() => target.querySelector(".cm-editor") !== null);
      return EditorView.findFromDOM(target.querySelector(".cm-editor") as HTMLElement)!;
    };
    return { texts, open };
  }

  it("a_character_typed_by_its_number_moves_no_line", async () => {
    const { open } = await opened("a\nb\nc");
    const view = await open();
    const lines = view.state.doc.toString();
    for (const [key, code] of [["ArrowDown", "Numpad2"], ["ArrowUp", "Numpad8"], ["ArrowLeft", "Numpad4"]]) {
      expect(pressAt(view.contentDOM, { key, code, altKey: true }).defaultPrevented, code).toBe(false);
    }
    expect(view.state.doc.toString()).toBe(lines);
    // The arrow keys themselves move the line.
    expect(pressAt(view.contentDOM, { key: "ArrowDown", code: "ArrowDown", altKey: true }).defaultPrevented).toBe(true);
    expect(view.state.doc.toString()).not.toBe(lines);
  });

  it("undo_and_redo_keep_each_line_break_of_the_file", async () => {
    const original = "a\r\nb\nc\rd\r\n😀";
    const { texts, open } = await opened(original);
    const view = await open();
    // Grouped deletions, one undo step: `\n`, then `\r` joined to it from behind, then a new line typed.
    view.dispatch({ changes: { from: 5, to: 6 }, userEvent: "delete.backward" });
    view.dispatch({ changes: { from: 3, to: 4 }, userEvent: "delete.backward" });
    const deleted = texts["a.txt"];
    expect(deleted).toBe("a\r\nbcd\r\n😀");
    view.dispatch({ changes: { from: 0, to: 2, insert: "x\ny\n" }, userEvent: "input.paste" });
    expect(texts["a.txt"]).toBe("x\r\ny\r\nbcd\r\n😀");
    while (undo(view));
    expect(texts["a.txt"]).toBe(original);
    while (redo(view));
    expect(texts["a.txt"]).toBe("x\r\ny\r\nbcd\r\n😀");
    while (undo(view));
    expect(texts["a.txt"]).toBe(original);
  });

  it("undo_brings_back_the_only_line_break_of_the_file", async () => {
    const { texts, open } = await opened("a\r\nb");
    const view = await open();
    view.dispatch({ changes: { from: 1, to: 2 }, userEvent: "delete" });
    expect(texts["a.txt"]).toBe("ab");
    undo(view);
    expect(texts["a.txt"]).toBe("a\r\nb");
  });

  it("undo_after_two_line_breaks_joined_into_one_keeps_editor_and_file_alike", async () => {
    const { texts, open } = await opened("a\rx\nb");
    const view = await open();
    view.dispatch({ changes: { from: 2, to: 3 }, userEvent: "delete" });
    await until(() => view.state.doc.lines === 2);
    expect(texts["a.txt"]).toBe("a\r\nb");
    undo(view);
    await Promise.resolve();
    expect(texts["a.txt"].replace(/\r\n|\r/g, "\n")).toBe(view.state.doc.toString());
    expect(texts["a.txt"]).toContain("x");
  });

  it("undo_keeps_the_line_breaks_after_an_edit_in_another_view", async () => {
    const { texts, open } = await opened("a\r\nb\nc");
    const first = await open();
    const second = await open();
    first.dispatch({ changes: { from: 3, to: 4 }, userEvent: "delete" });
    flushSync();
    expect(second.state.doc.toString()).toBe("a\nbc");
    second.dispatch({ changes: { from: 0, insert: "top\n" }, userEvent: "input" });
    flushSync();
    expect(first.state.doc.toString()).toBe("top\na\nbc");
    undo(first);
    flushSync();
    expect(texts["a.txt"]).toBe("top\r\na\r\nb\nc");
    expect(second.state.doc.toString()).toBe("top\na\nb\nc");
  });

  it("crlf_text_from_the_buffer_keeps_typing_in_place", async () => {
    const texts = reactive<Record<string, string>>({});
    const edited: string[] = [];
    const ws = {
      texts: {
        open: async (path: string) => path in texts,
        get: (path: string) => (path in texts ? { text: texts[path] } : undefined),
        edit: (_path: string, text: string) => edited.push(text),
      },
      keepOpen: () => undefined,
    } as unknown as Workspace;
    texts["a.txt"] = "a\r\nb";
    const tab = reactive({ id: "t", target: { type: "file", path: "a.txt" }, preview: false }) as unknown as Tab;
    const target = document.createElement("div");
    document.body.append(target);
    mountTest(TextEditor, { target, props: { ws, tab } });
    await until(() => target.querySelector(".cm-editor") !== null);
    const view = EditorView.findFromDOM(target.querySelector(".cm-editor") as HTMLElement);
    if (!view) throw new Error("no editor");
    // Another tab or the disk changes the text; then typing here goes onto that text.
    texts["a.txt"] = "a\r\nb\r\nc";
    flushSync();
    expect(view.state.doc.toString()).toBe("a\nb\nc");
    view.dispatch({ changes: { from: 5, insert: "d" }, userEvent: "input" });
    expect(edited).toEqual(["a\r\nb\r\ncd"]);
  });

  it("a_buffer_update_right_after_a_join_wins", async () => {
    const texts = reactive<Record<string, string>>({});
    const ws = {
      texts: {
        open: async (path: string) => path in texts,
        get: (path: string) => (path in texts ? { text: texts[path] } : undefined),
        edit: (path: string, text: string) => (texts[path] = text),
      },
      keepOpen: () => undefined,
    } as unknown as Workspace;
    texts["a.txt"] = "a\rx\nb";
    const tab = reactive({ id: "t", target: { type: "file", path: "a.txt" }, preview: false }) as unknown as Tab;
    const target = document.createElement("div");
    document.body.append(target);
    mountTest(TextEditor, { target, props: { ws, tab } });
    await until(() => target.querySelector(".cm-editor") !== null);
    const view = EditorView.findFromDOM(target.querySelector(".cm-editor") as HTMLElement);
    if (!view) throw new Error("no editor");
    view.dispatch({ changes: { from: 2, to: 3, insert: "" }, userEvent: "delete" });
    // In the same tick another tab of the file replaces the text.
    texts["a.txt"] = "Q\r\nR";
    flushSync();
    await Promise.resolve();
    expect(view.state.doc.toString()).toBe("Q\nR");
  });

  it("joined_line_breaks_show_as_one_in_the_text_tab", async () => {
    const { ws, arrive } = workspace();
    const edited: string[] = [];
    (ws.texts as { edit: (path: string, text: string) => void }).edit = (_path, text) => edited.push(text);
    const tab = reactive({ id: "t", target: { type: "file", path: "a.txt" }, preview: false }) as unknown as Tab;
    const target = document.createElement("div");
    document.body.append(target);
    mountTest(TextEditor, { target, props: { ws, tab } });
    flushSync();
    arrive("a.txt", "a\rx\nb");
    await until(() => target.querySelector(".cm-editor") !== null);
    const view = EditorView.findFromDOM(target.querySelector(".cm-editor") as HTMLElement);
    if (!view) throw new Error("no editor");
    view.dispatch({ changes: { from: 2, to: 3, insert: "" }, userEvent: "delete" });
    await until(() => view.state.doc.lines === 2);
    expect(edited).toEqual(["a\r\nb"]);
    view.dispatch({ changes: { from: view.state.doc.length, insert: "c" }, userEvent: "input" });
    expect(edited[1]).toBe("a\r\nbc");
  });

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
