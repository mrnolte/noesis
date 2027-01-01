import { flushSync } from "svelte";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import type { TextBlock, TextRun } from "../api/bindings";
import { CoreError } from "../api/core";
import { foreign } from "../i18n/i18n.svelte";
import { cleanUp, mountTest, until } from "../../test/helpers";
import MarkdownView from "./MarkdownView.svelte";

afterEach(() => cleanUp());

const text = (text: string): TextRun => ({ type: "Text", text, bold: false, italic: false });
const link = (text: string, href: string): TextRun => ({ type: "Link", text, href });
const p = (...runs: TextRun[]): TextBlock => ({ type: "Paragraph", gap: 0, runs });

/** What came into view so far, for each image that waits for it. */
let sight: ((seen: boolean) => void)[] = [];
beforeEach(() => {
  sight = [];
  globalThis.IntersectionObserver = class {
    constructor(seen: (entries: { isIntersecting: boolean }[]) => void) {
      sight.push((isIntersecting) => seen([{ isIntersecting }]));
    }
    observe() {}
    disconnect() {}
  } as never;
});

function shown(blocks: TextBlock[], image: (src: string) => Promise<string> = () => Promise.reject(new Error("none"))) {
  const opened: string[] = [];
  const view = mountTest(MarkdownView, { target: document.body, props: { blocks, image, onlink: (href: string) => opened.push(href) } });
  flushSync();
  return { view, opened, root: document.querySelector<HTMLElement>(".doc")! };
}

describe("rendered Markdown", () => {
  it("links_are_reached_and_opened_by_keyboard", () => {
    const { opened, root } = shown([p(text("see "), link("the notes", "notes.md"), link("", "https://e.org"))]);
    const links = [...root.querySelectorAll<HTMLElement>('[role="link"]')];
    expect(links.map((it) => [it.tabIndex, it.textContent, it.title])).toEqual([
      [0, "the notes", "notes.md"],
      [0, "https://e.org", "https://e.org"],
    ]);
    links[0].dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    links[1].dispatchEvent(new MouseEvent("click", { bubbles: true, ctrlKey: true }));
    links[0].dispatchEvent(new KeyboardEvent("keydown", { key: "a", bubbles: true }));
    expect(opened).toEqual(["notes.md", "https://e.org"]);
    // The webview itself must have no address to go to.
    expect(root.querySelector("[href]")).toBeNull();
  });

  it("an_anchor_leads_to_its_heading", () => {
    const heading = (anchor: string): TextBlock => ({ type: "Heading", gap: 0, level: 2, anchor, runs: [text(anchor)] });
    const { view, root } = shown([heading("one"), { type: "Quote", blocks: [heading("one-1")] }]);
    const seen: Element[] = [];
    Element.prototype.scrollIntoView = function () {
      seen.push(this);
    };
    expect(view.reveal("one-1")).toBe(true);
    expect(view.reveal("gone")).toBe(false);
    expect(seen).toEqual([root.querySelector("blockquote h2")]);
    expect(document.activeElement).toBe(seen[0]);
  });

  it("a_table_shows_its_head_its_cells_and_their_alignment", () => {
    const { root } = shown([{ type: "Table", gap: 0, align: ["None", "Right"], head: [[text("a")], [text("b")]], rows: [[[text("1")], []]] }]);
    expect([...root.querySelectorAll("thead th")].map((it) => it.textContent)).toEqual(["a", "b"]);
    const cells = [...root.querySelectorAll<HTMLElement>("tbody td")];
    expect(cells.map((it) => [it.textContent, it.style.textAlign])).toEqual([["1", ""], ["", "right"]]);
  });

  it("every_block_has_the_element_a_screen_reader_knows", () => {
    const { root } = shown([
      { type: "Heading", gap: 0, level: 4, anchor: "h", runs: [text("h")] },
      { type: "List", start: 3, items: [[p(text("three"))], [p(text("four")), { type: "List", start: null, items: [[p(text("in"))]] }]] },
      { type: "Code", gap: 0, lang: null, text: "a\n  b", highlights: [] },
      { type: "Rule", gap: 0 },
      p({ type: "Code", text: "c" }, { type: "Math", display: false, tex: "\\frac{1}{" }, { type: "Text", text: "both", bold: true, italic: true }),
    ]);
    expect(root.querySelector("h4")?.textContent).toBe("h");
    expect(root.querySelector("ol")?.start).toBe(3);
    expect([...root.querySelectorAll("ol > li > p")].map((it) => it.textContent)).toEqual(["three", "four"]);
    expect(root.querySelector("ol li ul li")?.textContent).toBe("in");
    expect(root.querySelector("pre")?.textContent).toBe("a\n  b");
    expect(root.querySelector("hr")).not.toBeNull();
    expect([...root.querySelectorAll("p code")].map((it) => it.textContent)).toEqual(["c", "$\\frac{1}{$"]);
    expect(root.querySelector("strong")?.textContent).toBe("both");
  });

  const picture = (alt: string, src: string, href: string | null = null): TextRun => ({ type: "Image", alt, src, href });

  it("an_image_is_loaded_once_it_comes_into_view", async () => {
    const asked: string[] = [];
    const { root, opened } = shown([p(picture("first", "a.png")), p(picture("second", "b.png", "b.md"))], (src) => (asked.push(src), Promise.resolve(`data:image/png;base64,${src}`)));
    expect(root.textContent).toContain("first");
    sight[0](false);
    expect(asked).toEqual([]);
    sight[1](true);
    await until(() => root.querySelector("img") !== null);
    expect(asked).toEqual(["b.png"]);
    const img = root.querySelector("img")!;
    expect([img.getAttribute("src"), img.alt]).toEqual(["data:image/png;base64,b.png", "second"]);
    img.click();
    expect(opened).toEqual(["b.md"]);
  });

  it("an_image_that_cannot_show_says_why", async () => {
    const gone = new CoreError({ code: "NotFound", message: foreign("gone.png does not exist") } as never);
    const { root } = shown([p(picture("the plan", "gone.png")), p(picture("", "broken.png"))], (src) => (src === "gone.png" ? Promise.reject(gone) : Promise.resolve("data:image/png;base64,x")));
    for (const see of sight) see(true);
    await until(() => root.querySelector("img") !== null);
    root.querySelector("img")!.dispatchEvent(new Event("error"));
    flushSync();
    expect([...root.querySelectorAll("p")].map((it) => it.textContent)).toEqual(["the plan (gone.png does not exist)", "broken.png (The Image Is Damaged)"]);
    expect(root.querySelector("img")).toBeNull();
  });
});
