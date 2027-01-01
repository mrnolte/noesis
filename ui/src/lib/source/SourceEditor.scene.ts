// The source text of an ontology with every color of the highlighting, each on the active line too, and marks of problems;
// and the source of an entity with read-only lines of another ontology.

import { EditorView } from "@codemirror/view";
import { beforeAll, expect, test } from "vitest";
import { page, userEvent } from "vitest/browser";
import type { HighlightDto, InputDto, LineOrigin, Message, ModelChanged, ProblemGroups, ProblemMark, SourceView, StripeMark } from "../api/bindings";
import { shownAt } from "../fixtures";
import { coreMock, LOOKS, MFG, mockApp, mounted, projectInfo, settled, shoot, until } from "../scene";
import { foreign, msg } from "../i18n/i18n.svelte";
import { emitCore } from "../../test/helpers";
import { setPopupContext } from "../popup/side.svelte";
import { Workspace } from "../shell/workspace.svelte";
import SourceEditor from "./SourceEditor.svelte";

/** A piece of a text, its capture and the severity of a problem there. */
type Piece = string | [text: string, capture: string | null, severity?: ProblemMark["severity"]];

/** The text of `pieces` with what the core tells of it. */
function highlighted(pieces: Piece[]) {
  let text = "";
  const highlights: HighlightDto[] = [];
  const problems: ProblemMark[] = [];
  for (const piece of pieces) {
    const [part, capture, severity] = typeof piece === "string" ? [piece, null, undefined] : piece;
    const range = { from: text.length, to: text.length + part.length };
    if (capture) highlights.push({ ...range, capture });
    if (severity) problems.push({ ...range, severity, ids: [`d${range.from}`] });
    text += part;
  }
  return { text, highlights, problems };
}

/** The first line, which is the active one, has every color. */
const TURTLE = highlighted([
  ["mfg:", "namespace"], ["Machine", "type.name"], " ", ["a", "keyword"], " ", ["owl:", "namespace"], ["Class", "variable"], " ", [";", "punctuation"], " ",
  ["rdfs:label", "property"], " ", ['"Machine"', "string"], [" , ", "punctuation"], ["42", "number"], " ", ["<https://w3id.org/acme/mfg>", "string.special.url"], " ", ["# a machine", "comment"], "\n",
  ["@prefix", "keyword"], " ", ["mfg:", "namespace"], " ", ["<https://w3id.org/acme/mfg#>", "string.special.url"], " ", [".", "punctuation"], "\n",
  ["@prefix", "keyword"], " ", ["prov:", "namespace", "WeakWarning"], " ", ["<http://www.w3.org/ns/prov#>", "string.special.url"], " ", [".", "punctuation"], "\n",
  ["# Assets", "comment"], "\n",
  ["mfg:", "namespace"], ["Spindle", "variable", "Error"], " ", ["a", "keyword"], " ", ["owl:", "namespace"], ["Class", "variable"], " ", [";", "punctuation"], "\n",
  "    ", ["rdfs:comment", "property"], " ", ['"Turns the tool"', "string", "Warning"], " ", [";", "punctuation"], "\n",
  "    ", ["mfg:maxSpeed", "property"], " ", ["24000", "number"], " ", [".", "punctuation"], "\n",
]);

/** The problems of the text by severity, as the core counts them for its pill. */
const COUNTED: ProblemGroups = {
  revision: 4,
  stand: 1,
  partial: false,
  made: 1,
  groups: (["Error", "Warning", "WeakWarning"] as const).map((severity) => {
    const ids = TURTLE.problems.filter((mark) => mark.severity === severity).flatMap((mark) => mark.ids);
    const none = { error: 0, warning: 0, weak_warning: 0, info: 0 };
    return { key: { type: "Severity", severity }, entity: null, counts: { ...none, [{ Error: "error", Warning: "warning", WeakWarning: "weak_warning" }[severity]]: ids.length }, ids };
  }),
};
/** Their marks along the scroll bar. */
const LINES = TURTLE.text.split("\n").length;
const STRIPE: StripeMark[] = TURTLE.problems.map(({ from, severity }) => {
  const line = TURTLE.text.slice(0, from).split("\n").length;
  return { at: (line - 1) / LINES, severity, line };
});

const MANCHESTER = highlighted([
  ["Class:", "keyword"], " ", ["Machine", "variable"], "\n",
  "    ", ["SubClassOf:", "keyword"], "\n",
  "        ", ["Asset", "variable"], [",", "punctuation"], "\n",
  "        ", ["hasPart", "variable"], " ", ["some", "keyword"], " ", ["Controller", "variable"], "\n",
  "    ", ["Annotations:", "keyword"], " ", ["rdfs:label", "property"], " ", ['"Machine"', "string"], ["@en", "string"], "\n",
]);
const ORIGINS: LineOrigin[] = [{ doc: null, editable: true }, { doc: null, editable: true }, { doc: 3, editable: true }, { doc: 0, editable: false }, { doc: 3, editable: true }, { doc: null, editable: true }];

const BFO = { id: 0, name: "bfo-2020", path: shownAt("/p/acme-mfg/imports/bfo-2020.owl"), editable: false, dirty: false, gone: false };
const MFG_DOC = { id: 3, name: "mfg", path: shownAt("/p/acme-mfg/ontologies/mfg.ttl"), editable: true, dirty: false, gone: false };

const SCENES: { name: string; target: Parameters<Workspace["openTab"]>[0] }[] = [
  { name: "text", target: { type: "ontology", doc: 3 } },
  { name: "entity", target: { type: "entity", iri: `${MFG}Machine` } },
];

for (const look of LOOKS) {
  for (const { name, target } of SCENES) {
    test(`scene_source_${name}_${look.name}`, async () => {
      mockApp(look, (cmd, args) => {
        if (cmd === "open_source") return { editor: 1, view: { version: 4, partial: false, doc: MFG_DOC, format: "Turtle", language: "turtle", text: TURTLE.text, editable: true, reason: null } };
        if (cmd === "source_decorations") return { version: 4, doc: 3, highlights: TURTLE.highlights, folds: [], broken: [], problems: TURTLE.problems, provisional: false };
        if (cmd === "problem_groups") return COUNTED;
        if (cmd === "source_problem_marks") return STRIPE;
        if (cmd === "view_entity_source") return { revision: 4, iri: `${MFG}Machine`, text: MANCHESTER.text, lines: ORIGINS, highlights: MANCHESTER.highlights, folds: [], documents: [BFO, MFG_DOC] };
        return coreMock(cmd, args);
      });
      const ws = new Workspace();
      ws.project = projectInfo();
      ws.current = 3;
      ws.openTab(target);
      const tab = ws.tab(ws.active);
      if (!tab) throw new Error("no tab");
      tab.mode = "source";
      await mounted(SourceEditor, { ws, tab }, async () => {
        const app = document.getElementById("app") as HTMLElement;
        app.style.cssText = "width: 860px; height: 220px";
        await until(() => document.querySelector(".cm-kw") !== null, "the colors of the text");
        if (name === "text") {
          await until(() => document.querySelector(".src .pill") !== null, "the pill");
          await until(() => document.querySelectorAll(".ovs-mark").length === STRIPE.length, "the marks along the scroll bar");
          expect([...document.querySelectorAll(".src .pill .n")].map((n) => n.textContent?.trim())).toEqual(["1", "1", "1"]);
        }
        await settled();
        await shoot(page.elementLocator(app), `source-${name}-${look.name}`);
      });
      ws.stop();
    });
  }
}

/** A mark of line 15 in an editor of `height`, which writes down where the popups pin. `hold` keeps every frame back from
 *  then on, so that the editor scrolls no sooner than something reads where a place is; `release` lets them go. */
async function jumping(
  height: number,
  check: (at: { mark: () => number; pinned: number[]; hold: () => void; release: () => void; asked: () => number }) => Promise<void>,
) {
  const text = highlighted([...Array.from({ length: 14 }, (_, i) => `# line ${i}\n`), ["Wrong", null, "Error"], "\n", ...Array.from({ length: 60 }, () => "# more\n")]);
  let asked = 0;
  mockApp(LOOKS[0], (cmd, args) => {
    if (cmd === "open_source") return { editor: 1, view: { version: 4, partial: false, doc: MFG_DOC, format: "Turtle", language: "turtle", text: text.text, editable: true, reason: null } };
    if (cmd === "source_decorations") {
      asked++;
      return { version: 4, doc: 3, highlights: [], folds: [], broken: [], problems: text.problems, provisional: false };
    }
    if (cmd === "source_next_problem") return text.problems[0];
    if (cmd === "source_problem_marks") return [{ at: 0.2, severity: "Error", line: 15 }];
    if (cmd === "diagnostics_by_id") return [];
    return coreMock(cmd, args);
  });
  const ws = new Workspace();
  ws.project = projectInfo();
  ws.current = 3;
  ws.openTab({ type: "ontology", doc: 3 });
  const tab = ws.tab(ws.active)!;
  tab.mode = "source";
  const pinned: number[] = [];
  const editor = ((anchor: never, props: never) => {
    setPopupContext({ revision: () => 4, tagClass: () => "", showAt: () => undefined, pin: (element) => void pinned.push(element.getBoundingClientRect().top) });
    return (SourceEditor as unknown as (anchor: never, props: never) => object)(anchor, props);
  }) as unknown as typeof SourceEditor;
  const frames = window.requestAnimationFrame;
  let held: FrameRequestCallback[] = [];
  const hold = () => void (window.requestAnimationFrame = (run) => 1e9 + held.push(run));
  const release = () => {
    window.requestAnimationFrame = frames;
    for (const run of held) frames.call(window, run);
    held = [];
  };
  try {
    await mounted(editor, { ws, tab }, async () => {
      const app = document.getElementById("app") as HTMLElement;
      app.style.cssText = `width: 860px; height: ${height}px`;
      await until(() => document.querySelector("[data-problems]") !== null, "the mark");
      await until(() => document.querySelector(".ovs-mark") !== null, "the mark along the scroll bar");
      await settled();
      document.querySelector<HTMLElement>(".cm-content")!.focus();
      const mark = () => document.querySelector("[data-problems]")!.getBoundingClientRect().top;
      await check({ mark, pinned, hold, release, asked: () => asked });
    });
  } finally {
    release();
    ws.stop();
  }
}

/** The ways to a problem whose popup pins there. */
const JUMPS = {
  problem: () => document.querySelector(".cm-content")!.dispatchEvent(new KeyboardEvent("keydown", { key: "F2", code: "F2", keyCode: 113, bubbles: true, cancelable: true })),
  mark: () => document.querySelector(".ovs-mark")!.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, button: 0 })),
};

test("a_jump_pins_its_popup_where_the_editor_scrolled_to", async () => {
  // The line is drawn already, just beneath what shows.
  await jumping(220, async ({ mark, pinned }) => {
    expect(mark(), "out of sight").toBeGreaterThan(220);
    await userEvent.keyboard("{F2}");
    await until(() => pinned.length > 0, "the popup");
    await settled();
    expect(mark(), "in sight").toBeLessThan(200);
    expect(pinned).toEqual([mark()]);
  });
});

for (const [way, jump] of Object.entries(JUMPS)) {
  test(`a_popup_of_a_${way}_pins_where_the_editor_scrolls_to_also_when_the_marks_come_first`, async () => {
    await jumping(220, async ({ mark, pinned, hold, release }) => {
      expect(mark(), "out of sight").toBeGreaterThan(220);
      hold();
      jump();
      await until(() => pinned.length > 0, "the popup");
      release();
      await settled();
      expect(mark(), "in sight").toBeLessThan(200);
      expect(pinned).toEqual([mark()]);
    });
  });

  test(`a_popup_of_a_${way}_pins_in_sight_without_scrolling`, async () => {
    await jumping(600, async ({ mark, pinned }) => {
      expect(mark(), "in sight").toBeLessThan(500);
      jump();
      await until(() => pinned.length > 0, "the popup");
      await settled();
      expect(pinned).toEqual([mark()]);
    });
  });

  test(`a_popup_of_a_${way}_stays_away_once_the_user_scrolls_on`, async () => {
    await jumping(220, async ({ pinned, hold, release, asked }) => {
      const before = asked();
      const line = () => document.querySelector(".cm-activeLine")?.textContent;
      hold();
      jump();
      await until(() => line() === "Wrong", "the jump");
      expect(asked(), "the marks are on their way").toBe(before);
      document.querySelector(".cm-content")!.dispatchEvent(new WheelEvent("wheel", { bubbles: true, deltaY: 40 }));
      await until(() => asked() > before, "the marks");
      release();
      await settled();
      await new Promise((done) => setTimeout(done, 100));
      expect(pinned).toEqual([]);
    });
  });
}

test("the_text_stays_where_it_is_while_the_problems_are_counted_anew", async () => {
  let answer: ((value: unknown) => void) | undefined;
  let counted = [{ id: "d1", severity: "Error" }];
  mockApp(LOOKS[0], (cmd, args) => {
    if (cmd === "open_source") return { editor: 1, view: { version: 4, partial: false, doc: MFG_DOC, format: "Turtle", language: "turtle", text: TURTLE.text, editable: true, reason: null } };
    if (cmd === "source_decorations") return { version: 4, doc: 3, highlights: TURTLE.highlights, folds: [], broken: [], problems: [], provisional: false };
    if (cmd === "input_text") return new Promise((resolve) => (answer = resolve));
    if (cmd === "problem_groups") return { revision: 4, stand: 1, partial: false, groups: counted.map(({ id, severity }) => ({ key: { type: "Severity", severity }, ids: [id] })) };
    return coreMock(cmd, args);
  });
  const ws = new Workspace();
  ws.project = projectInfo();
  ws.current = 3;
  ws.openTab({ type: "ontology", doc: 3 });
  const tab = ws.tab(ws.active)!;
  tab.mode = "source";
  await mounted(SourceEditor, { ws, tab }, async () => {
    const app = document.getElementById("app") as HTMLElement;
    app.style.cssText = "width: 860px; height: 220px";
    const pill = () => document.querySelector(".src .pill");
    const top = () => document.querySelector(".cm-content")!.getBoundingClientRect().top;
    await until(() => document.querySelector(".cm-content") !== null, "the text");
    const first = top();
    expect(first, "the text begins at the top").toBe(app.getBoundingClientRect().top);
    const checking = () => document.querySelector(".src .busy") !== null;
    await until(() => pill() !== null, "the pill");
    await settled();
    const places = () => [top(), pill()?.getBoundingClientRect().left];
    const before = places();
    expect(before[0], "with the pill").toBe(first);
    document.querySelector<HTMLElement>(".cm-content")!.focus();
    await userEvent.keyboard("x");
    await until(() => answer !== undefined && checking(), "the input on its way");
    expect(places(), "while the core reads").toEqual(before);
    answer!({ applied: false, version: 4, joined: [], resync: null, message: { id: "", args: [], text: "Expected a dot" }, diagnostics: [], drafts: null });
    await until(() => !checking(), "the refusal");
    expect(places(), "once refused").toEqual(before);
    counted = [];
    answer = undefined;
    await userEvent.keyboard("y");
    await until(() => answer !== undefined, "the next input");
    answer!({ applied: true, version: 5, joined: [], resync: null, message: null, diagnostics: [], drafts: null });
    await until(() => pill() === null, "a text without problems");
    expect(top(), "without problems").toBe(first);
  });
  ws.stop();
});

/** One row that ends beneath the pill, without a place to wrap. The same font is wider on some systems than on others. */
let wide = "";
beforeAll(async () => {
  const some = document.createElement("span");
  some.style.cssText = "position: absolute; font: var(--size-mono) var(--font-mono)";
  some.textContent = "x".repeat(100);
  document.body.append(some);
  await document.fonts.load(getComputedStyle(some).font);
  const letters = Math.floor(795 / (some.getBoundingClientRect().width / 100));
  some.remove();
  wide = `# ${"x".repeat(letters - 2)}`;
});

/** The source of ontology 3 with `lines`, one error and the pill over it, in an editor of 860 by 220 px. */
async function underPill(lines: string[], look: (typeof LOOKS)[number], scene: (at: { ws: Workspace; text: string; pill: () => DOMRect; caret: () => DOMRect }) => Promise<void>, lock: Message | null = null) {
  const text = lines.join("\n");
  mockApp(look, (cmd, args) => {
    if (cmd === "open_source") return { editor: 1, view: { version: 4, partial: false, doc: MFG_DOC, format: "Turtle", language: "turtle", text, editable: lock === null, reason: lock } };
    if (cmd === "source_decorations") return { version: 4, doc: 3, highlights: [], folds: [], broken: [], problems: [], provisional: false };
    if (cmd === "source_problem_marks") return [{ at: 0.5, severity: "Error", line: 2 }];
    if (cmd === "problem_groups") return { revision: 4, stand: 1, partial: false, groups: [{ key: { type: "Severity", severity: "Error" }, ids: ["d1"] }] };
    return coreMock(cmd, args);
  });
  const ws = new Workspace();
  ws.project = projectInfo();
  ws.current = 3;
  ws.openTab({ type: "ontology", doc: 3 });
  const tab = ws.tab(ws.active)!;
  tab.mode = "source";
  await mounted(SourceEditor, { ws, tab }, async () => {
    (document.getElementById("app") as HTMLElement).style.cssText = "width: 860px; height: 220px";
    await until(() => document.querySelector(".src .pill") !== null, "the pill");
    await until(() => document.querySelector(".ovs-mark") !== null, "the mark along the scroll bar");
    await settled();
    const box = (selector: string) => document.querySelector(selector)!.getBoundingClientRect();
    const first = text.indexOf(wide);
    if (first >= 0) {
      const [start, end] = [first, first + wide.length].map((at, i) => ws.sources.get(ws.active!)!.coordsAtPos(at, i === 0 ? 1 : -1)!);
      expect(end.top, "the wide line takes one row").toBe(start.top);
      expect(end.right > box(".src .over").left && end.right < box(".src .over").right, `the wide line ends beneath the pill, at ${end.right}`).toBe(true);
    }
    await scene({ ws, text, pill: () => box(".src .over"), caret: () => box(".cm-cursor-primary") });
  });
  ws.stop();
}

const apart = (a: DOMRect, b: DOMRect) => a.right <= b.left || b.right <= a.left || a.bottom <= b.top || b.bottom <= a.top;

for (const look of LOOKS.filter(({ language }) => language === "English")) {
  test(`the_pill_floats_over_the_text_beside_the_scroll_bar_and_takes_only_its_own_clicks_${look.name}`, async () => {
    await underPill(Array.from({ length: 60 }, () => wide), look, async ({ pill }) => {
      const at = pill();
      const text = document.querySelector(".cm-scroller")!;
      const area = text.getBoundingClientRect();
      const inside = [at.top >= area.top, at.right <= document.querySelector(".ovs-y")!.getBoundingClientRect().left, at.bottom < area.top + 40];
      expect(inside).toEqual([true, true, true]);
      const hit = (x: number, y: number) => document.elementFromPoint(x, y)!;
      const middle = (at.top + at.bottom) / 2;
      expect(hit(at.left + 3, middle).closest(".over"), "the pill covers the text").not.toBeNull();
      const around = [hit(at.left - 2, middle), hit(at.left + 20, at.bottom + 2)];
      expect(around.map((element) => element.closest(".cm-content") !== null), "the text around it").toEqual([true, true]);
      expect(hit(at.right + 6, area.top + 110).className, "the marks").toContain("ovs-mark");
      const ground = getComputedStyle(document.querySelector(".src .over")!);
      expect(ground.backgroundColor, "covers what is beneath").toMatch(/^rgb\(/);
      expect(ground.borderTopWidth).toBe("1px");
      const targets = [...document.querySelectorAll(".src .over button")].map((button) => button.getBoundingClientRect());
      expect(targets.every((target) => target.width >= 24 && target.height >= 24), "room for a finger").toBe(true);
      text.scrollTop = 300;
      await settled();
      expect(pill(), "once scrolled").toEqual(at);
      document.getElementById("app")!.style.setProperty("--float-right", "110px");
      expect(area.right - pill().right, "beside the tools of the focus mode").toBe(110);
    });
  });
}

test("the_pill_makes_way_for_the_caret_and_a_place_found_beneath_it", async () => {
  await underPill([wide, wide, "", "# short", ...Array.from({ length: 60 }, () => wide)], LOOKS[0], async ({ ws, pill, caret }) => {
    const home = pill();
    const top = () => document.querySelector(".cm-content")!.getBoundingClientRect().top;
    const before = top();
    document.querySelector<HTMLElement>(".cm-content")!.focus();
    await settled();
    expect(pill(), "the caret at the start").toEqual(home);
    await userEvent.keyboard("{End}");
    await settled();
    expect(apart(pill(), caret()), "the caret at the end").toBe(true);
    expect(pill().top).toBeGreaterThan(home.top);
    expect([pill().left, top()], "nothing else moves").toEqual([home.left, before]);
    await userEvent.keyboard("{Home}");
    await settled();
    expect(pill(), "back again").toEqual(home);
    const editor = ws.sources.get(ws.active!)!;
    const found = { anchor: wide.length - 8, head: wide.length - 3 };
    editor.dispatch({ selection: found, scrollIntoView: true });
    await settled();
    const [from, to] = [editor.coordsAtPos(found.anchor)!, editor.coordsAtPos(found.head)!];
    expect(apart(pill(), new DOMRect(from.left, from.top, to.right - from.left, from.bottom - from.top)), "a place found").toBe(true);
    // Further down the text, where it scrolled beneath the pill.
    editor.dispatch({ selection: { anchor: editor.state.doc.line(30).to }, effects: EditorView.scrollIntoView(editor.state.doc.line(30).from, { y: "start", yMargin: 0 }) });
    await settled();
    expect(apart(pill(), caret()), "scrolled beneath it").toBe(true);
  });
});

test("the_pill_covers_neither_end_of_a_selection_over_several_lines", async () => {
  await underPill(Array.from({ length: 60 }, () => wide), LOOKS[0], async ({ ws, pill, caret }) => {
    const editor = ws.sources.get(ws.active!)!;
    editor.focus();
    const end = (line: number) => editor.state.doc.line(line).to;
    for (const [anchor, head] of [[2, end(2)], [end(1), end(2)], [end(2), 2], [2, end(3)]]) {
      editor.dispatch({ selection: { anchor, head } });
      await settled();
      expect(apart(pill(), caret()), `${anchor} to ${head}`).toBe(true);
      const from = editor.coordsAtPos(Math.min(anchor, head))!;
      expect(apart(pill(), new DOMRect(from.left, from.top, 1, from.bottom - from.top)), `the start of ${anchor} to ${head}`).toBe(true);
    }
  });
});

test("the_pill_only_makes_way_downwards_while_a_selection_is_dragged", async () => {
  await underPill(Array.from({ length: 60 }, () => wide), LOOKS[0], async ({ ws, pill, caret }) => {
    const editor = ws.sources.get(ws.active!)!;
    const home = pill();
    const at = (line: number, column: number) => {
      const { left, top, bottom } = editor.coordsAtPos(editor.state.doc.line(line).from + column)!;
      return { clientX: left + 1, clientY: (top + bottom) / 2, bubbles: true, cancelable: true, button: 0, detail: 1 };
    };
    const places: number[] = [];
    const last = wide.length - 2;
    const press = at(1, 4);
    editor.contentDOM.dispatchEvent(new PointerEvent("pointerdown", { ...press, buttons: 1 }));
    editor.contentDOM.dispatchEvent(new MouseEvent("mousedown", { ...press, buttons: 1 }));
    for (const [line, column] of [[1, 40], [1, last], [2, last], [2, 20], [2, last], [3, last], [2, last], [1, last], [1, 40]]) {
      document.dispatchEvent(new MouseEvent("mousemove", { ...at(line, column), buttons: 1 }));
      await settled();
      expect(editor.state.doc.lineAt(editor.state.selection.main.head).number, "the line dragged to").toBe(line);
      expect(apart(pill(), caret()), `dragged to line ${line}, column ${column}`).toBe(true);
      places.push(pill().top);
    }
    expect(places[0], "not in its way yet").toBe(home.top);
    expect(places, "never back up").toEqual(places.toSorted((a, b) => a - b));
    expect(places.at(-1)).toBeGreaterThan(home.top);
    const release = at(1, 40);
    document.dispatchEvent(new PointerEvent("pointerup", release));
    document.dispatchEvent(new MouseEvent("mouseup", release));
    await settled();
    expect(pill(), "once released").toEqual(home);
  });
});

test("the_pill_is_back_at_its_place_once_the_caret_is_scrolled_out_of_sight", async () => {
  await underPill(Array.from({ length: 60 }, () => wide), LOOKS[0], async ({ pill, caret }) => {
    const home = pill();
    document.querySelector<HTMLElement>(".cm-content")!.focus();
    await userEvent.keyboard("{End}");
    await until(() => pill().top > home.top, "the way made for the caret");
    const text = document.querySelector(".cm-scroller")!;
    text.scrollTop = 400;
    await until(() => pill().top === home.top, "its place");
    text.scrollTop = 0;
    await until(() => pill().top > home.top, "the way made again");
    expect(apart(pill(), caret())).toBe(true);
  });
});

test("a_locked_text_is_read_with_the_keys_and_stays_as_it_is", async () => {
  await underPill(Array.from({ length: 60 }, () => wide), LOOKS[0], async ({ ws, text, pill, caret }) => {
    const before = document.createElement("button");
    const after = document.createElement("button");
    document.body.prepend(before);
    document.body.append(after);
    const content = document.querySelector(".cm-content")!;
    const last = () => [...document.querySelectorAll<HTMLElement>(".src .over button")].at(-1)!;
    last().focus();
    await userEvent.keyboard("{Tab}");
    expect(document.activeElement, "Tab leads into the text").toBe(content);
    await userEvent.keyboard("{End}");
    await settled();
    expect(apart(pill(), caret()), "the end of the line").toBe(true);
    await userEvent.keyboard("x{Enter}{Backspace}{Delete}{Alt>}{ArrowDown}{/Alt}{ControlOrMeta>}x{/ControlOrMeta}");
    await userEvent.paste();
    expect(ws.sources.get(ws.active!)!.state.doc.toString()).toBe(text);
    await userEvent.keyboard("{Tab}");
    expect(document.activeElement, "Tab leads out again").toBe(after);
    await userEvent.keyboard("{Shift>}{Tab}{/Shift}");
    expect(document.activeElement).toBe(content);
    await userEvent.keyboard("{Shift>}{Tab}{/Shift}");
    expect(document.activeElement).toBe(last());
  }, msg("source-mapping"));
});

test("who_reads_a_locked_text_types_on_once_its_lock_falls", async () => {
  const lines = Array.from({ length: 60 }, (_, i) => `# line ${i}`);
  const read: SourceView = { version: 4, partial: true, doc: MFG_DOC, format: "Turtle", language: "turtle", text: lines.join("\n"), editable: false, reason: msg("source-mapping") };
  let view = read;
  const typed: InputDto[] = [];
  mockApp(LOOKS[0], (cmd, args) => {
    if (cmd === "open_source") return { editor: 1, view };
    if (cmd === "input_text") {
      const input = args.input as InputDto;
      typed.push(input);
      return { applied: true, seq: input.seq, version: input.base + 1, joined: [], resync: null, message: null, diagnostics: [], drafts: null };
    }
    if (cmd === "source_decorations") return { version: view.version, doc: 3, highlights: [], folds: [], broken: [], problems: [], provisional: false };
    return coreMock(cmd, args);
  });
  const ws = new Workspace();
  await ws.listen();
  ws.project = projectInfo();
  ws.current = 3;
  ws.openTab({ type: "ontology", doc: 3 });
  const tab = ws.tab(ws.active)!;
  tab.mode = "source";
  await mounted(SourceEditor, { ws, tab }, async () => {
    (document.getElementById("app") as HTMLElement).style.cssText = "width: 860px; height: 220px";
    await until(() => document.querySelector(".src-bar") !== null && document.querySelector(".host:not(.uncolored) .cm-content") !== null, "the locked text");
    await settled();
    const content = document.querySelector<HTMLElement>(".cm-content")!;
    content.focus();
    expect(document.activeElement).toBe(content);
    const shown = ws.sources.get(tab.id)!;
    const end = shown.state.doc.line(30).to;
    shown.dispatch({ selection: { anchor: end }, effects: EditorView.scrollIntoView(end, { y: "center" }) });
    await settled();
    const [caret, top] = [shown.state.selection.main.head, shown.scrollDOM.scrollTop];
    expect(top, "read further down").toBeGreaterThan(0);
    // Mapped: the same text, without its lock.
    view = { ...read, version: 5, partial: false, editable: true, reason: null };
    await emitCore("ModelChanged", {
      revision: 5, label: foreign("Map"), changed_docs: [], changed_iris: [], headers: [], prefixes: [], texts: [3], saved: [], current_ontology: false, current: null,
      documents_added: [], documents_removed: [], documents_moved: [], undo_forgotten: [], axioms: { added: [], removed: [], replaced: [] }, rerender: true, input: null,
    } satisfies ModelChanged);
    await until(() => document.querySelector(".src-bar") === null, "the lock gone");
    await settled();
    expect([document.activeElement === content, shown.state.selection.main.head, Math.abs(shown.scrollDOM.scrollTop - top) <= 40]).toEqual([true, caret, true]);
    await userEvent.keyboard("xy");
    await until(() => typed.length > 0, "the input");
    expect(typed[0]).toMatchObject({ base: 5, edits: [{ from: caret, to: caret, text: "xy" }] });
    expect(ws.sources.get(tab.id)!.state.selection.main.head).toBe(caret + 2);
    // While its events can still be ended.
    ws.stop();
    await settled();
  });
});

test("a_mark_of_the_scroll_bar_leads_to_a_line_beside_the_pill", async () => {
  await underPill(["", ...Array.from({ length: 60 }, () => wide)], LOOKS[0], async ({ pill }) => {
    document.querySelector(".ovs-mark")!.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, button: 0 }));
    await settled();
    const line = document.querySelector(".cm-activeLine")!.getBoundingClientRect();
    expect(apart(pill(), line)).toBe(true);
  });
});

test("the_sign_of_checking_leaves_the_numbers_where_they_are_on_the_ground_of_the_pill", async () => {
  await underPill([wide], LOOKS[0], async ({ pill }) => {
    const before = [pill(), document.querySelector(".src .pill")!.getBoundingClientRect()];
    document.querySelector<HTMLElement>(".cm-content")!.focus();
    await userEvent.keyboard("x");
    await until(() => document.querySelector(".src .busy") !== null, "the sign");
    const sign = document.querySelector(".src .busy")!.getBoundingClientRect();
    expect([pill(), document.querySelector(".src .pill")!.getBoundingClientRect()]).toEqual(before);
    expect(apart(sign, before[1]) && sign.left > before[0].left && sign.right < before[0].right).toBe(true);
  });
});
