// The source text of an ontology with every color of the highlighting, each on the active line too, and marks of problems;
// and the source of an entity with read-only lines of another ontology.

import { expect, test } from "vitest";
import { page, userEvent } from "vitest/browser";
import type { HighlightDto, LineOrigin, ProblemGroups, ProblemMark, StripeMark } from "../api/bindings";
import { shownAt } from "../fixtures";
import { coreMock, LOOKS, MFG, mockApp, mounted, projectInfo, settled, shoot, until } from "../scene";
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

test("a_jump_pins_its_popup_where_the_editor_scrolled_to", async () => {
  // The line is drawn already, just beneath what shows.
  const text = highlighted([...Array.from({ length: 14 }, (_, i) => `# line ${i}\n`), ["Wrong", null, "Error"], "\n", ...Array.from({ length: 60 }, () => "# more\n")]);
  mockApp(LOOKS[0], (cmd, args) => {
    if (cmd === "open_source") return { editor: 1, view: { version: 4, partial: false, doc: MFG_DOC, format: "Turtle", language: "turtle", text: text.text, editable: true, reason: null } };
    if (cmd === "source_decorations") return { version: 4, doc: 3, highlights: [], folds: [], broken: [], problems: text.problems, provisional: false };
    if (cmd === "source_next_problem") return text.problems[0];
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
  await mounted(editor, { ws, tab }, async () => {
    const app = document.getElementById("app") as HTMLElement;
    app.style.cssText = "width: 860px; height: 220px";
    await until(() => document.querySelector("[data-problems]") !== null, "the mark");
    await settled();
    const mark = () => document.querySelector("[data-problems]")!.getBoundingClientRect().top;
    expect(mark(), "out of sight").toBeGreaterThan(220);
    document.querySelector<HTMLElement>(".cm-content")!.focus();
    await userEvent.keyboard("{F2}");
    await until(() => pinned.length > 0, "the popup");
    await settled();
    expect(mark(), "in sight").toBeLessThan(200);
    expect(pinned).toEqual([mark()]);
  });
  ws.stop();
});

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
    const checking = () => document.querySelector(".src .busy") !== null;
    await until(() => pill() !== null, "the pill");
    await settled();
    const places = () => [document.querySelector(".cm-content")!.getBoundingClientRect().top, pill()?.getBoundingClientRect().left];
    const before = places();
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
    expect(places()[0], "without problems").toBe(before[0]);
  });
  ws.stop();
});
