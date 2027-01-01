// Whether the text of a scene can be read: each against the ground it is drawn on, as the browser lays them out, at any
// size. Not looked at: hover and selected text (the lists of `ci/contrast.test.mjs`), what is disabled, and text that is
// scrolled out of view, whole or in part.

import axe, { type AxeResults, type ElementContext, type RunOptions } from "axe-core";
import { GAPS } from "./theme/contrast-gaps";

/** Text that axe cannot judge in a scene. One without a hit is a mistake, so none outlives its reason. */
export interface Unjudged {
  /** What the name of the scene starts with. */
  scene: string;
  /** The element the text is in. */
  within: string;
  /** Why axe cannot judge it, in its words (`messageKey`); for any other reason the text still fails. */
  reason: string;
  why: string;
}

const UNJUDGED: readonly Unjudged[] = [
  { scene: "settings-target-popup-", within: ".dlg", reason: "bgOverlap", why: "behind the layer that closes the popup; `settings-targets` shows it uncovered" },
  { scene: "settings-target-popup-", within: ".dlg input", reason: "emptyValue", why: "the search field behind the same layer" },
  { scene: "settings-rules-severities-", within: ".dlg", reason: "bgOverlap", why: "behind the layer that closes the list; `settings-rules` shows it uncovered" },
  { scene: "settings-rules-severities-", within: ".dlg input", reason: "emptyValue", why: "the fields behind the same layer" },
];

/** What the names of the scenes without any text start with. */
const NO_TEXT: readonly string[] = [];

const LIMIT = { expected: 4.5 };
/** Single letters and signs count as text; large text has no limit of its own. The types of axe lack `checks`. */
const OPTIONS: RunOptions & { checks: Record<string, { options: object }> } = {
  runOnly: ["color-contrast"],
  resultTypes: ["violations", "incomplete", "passes"],
  elementRef: true,
  checks: { "color-contrast": { options: { ignoreLength: true, ignoreUnicode: false, contrastRatio: { normal: LIMIT, large: LIMIT } } } },
};

/** What axe says of the text it cannot judge, or that is too pale. */
interface Finding {
  messageKey?: string | null;
  fgColor?: string;
  bgColor?: string;
  contrastRatio?: number;
}

/** The text of the page that cannot be read or judged, in words; `scene` is the name of the picture. A page on which no
 *  text was judged is a problem too: its check would hold for anything. */
export async function unreadable(scene: string, unjudged: readonly Unjudged[] = UNJUDGED, noText: readonly string[] = NO_TEXT): Promise<string[]> {
  const restore = plain();
  const results = await judged().finally(restore);
  const known = gapColors();
  const here = unjudged.filter((exception) => scene.startsWith(exception.scene));
  const hit = new Set<Unjudged>();
  const problems: string[] = [];
  for (const [list, judged] of [["violations", true], ["incomplete", false]] as const) {
    for (const node of results.flatMap((result) => result[list]).flatMap((rule) => rule.nodes)) {
      const element = node.element;
      if (!element) throw new Error(`${scene}: no element for ${node.html}`);
      const found = (node.any[0]?.data ?? {}) as Finding;
      const exception = judged ? undefined : here.find(({ within, reason }) => reason === found.messageKey && element.closest(within));
      if (exception) hit.add(exception);
      if (exception || known.has(getComputedStyle(element).color)) continue;
      if (!judged && found.messageKey === "elmPartiallyObscured" && atEdge(element)) continue;
      const what = judged ? `${found.fgColor} on ${found.bgColor} has ${found.contrastRatio}:1` : `cannot be judged (${found.messageKey})`;
      problems.push(`${node.target.flat().join(" ")} “${(element.textContent ?? "").trim().slice(0, 40)}”: ${what}`);
    }
  }
  for (const { within, why } of here.filter((exception) => !hit.has(exception))) problems.push(`no text in ${within} needs the exception: ${why}`);
  const without = noText.find((start) => scene.startsWith(start));
  const some = results.flatMap((result) => [...result.passes, ...result.violations]).some((rule) => rule.nodes.length > 0);
  if (!some && without === undefined) problems.push("no text was judged");
  if (some && without !== undefined) problems.push(`text was judged, so the scene needs no exception: ${without}`);
  return problems;
}

/** What axe says of the text of the page. Lines of a source text that end beneath what floats over it, their start left of
 *  it, are judged without that: it covers them on purpose, and which ones depends on the font, so on the system. */
async function judged(): Promise<AxeResults[]> {
  const result = await axe.run(document, OPTIONS);
  const floating = [...document.querySelectorAll<HTMLElement>(".over")].filter((over) => over.parentElement?.querySelector(".cm-line"));
  const beneath = new Set<Element>();
  for (const rule of result.incomplete) {
    rule.nodes = rule.nodes.filter(({ element, any }) => {
      const overlapped = (any[0]?.data as Finding | null)?.messageKey === "bgOverlap";
      const line = element?.closest(".cm-line");
      const covering = element ? floating.filter((over) => meet(over, element)) : [];
      if (!overlapped || !element || !line || covering.length === 0 || covering.some((over) => !startsLeftOf(line, over))) return true;
      beneath.add(element);
      return false;
    });
  }
  if (beneath.size === 0) return [result];
  const before = floating.map((over) => over.style.display);
  for (const over of floating) over.style.display = "none";
  const without = await axe.run([...beneath] as unknown as ElementContext, OPTIONS).finally(() => floating.forEach((over, i) => (over.style.display = before[i])));
  return [result, without];
}

/** Whether the first letter of `line`, and so the start of each of its rows, lies left of `over`. */
function startsLeftOf(line: Element, over: Element): boolean {
  const first = document.createTreeWalker(line, NodeFilter.SHOW_TEXT, (node) => (node.nodeValue ? NodeFilter.FILTER_ACCEPT : NodeFilter.FILTER_SKIP)).nextNode();
  if (first === null) return false;
  const letter = document.createRange();
  letter.setStart(first, 0);
  letter.setEnd(first, 1);
  return letter.getBoundingClientRect().right <= over.getBoundingClientRect().left;
}

/** Whether `over` covers some of `element`. */
function meet(over: Element, element: Element): boolean {
  const a = over.getBoundingClientRect();
  return [...element.getClientRects()].some((b) => a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom);
}

/** Whether a list that scrolls cuts `element` off at its edge, and nothing else covers what shows of it. Which row that
 *  is, if any, depends on the measures of the font, so on the system: no exception of a scene could name it. */
function atEdge(element: Element): boolean {
  const box = element.getBoundingClientRect();
  for (let list = element.parentElement; list !== null; list = list.parentElement) {
    const { overflowX, overflowY } = getComputedStyle(list);
    const edge = list.getBoundingClientRect();
    const cut =
      (/auto|scroll/.test(overflowY) && (box.top < edge.top || box.bottom > edge.bottom)) ||
      (/auto|scroll/.test(overflowX) && (box.left < edge.left || box.right > edge.right));
    if (cut) return !covered(element, box, edge);
  }
  return false;
}

/** Whether something else lies over what shows of `element`, with the place `box`, within `edge`. */
function covered(element: Element, box: DOMRect, edge: DOMRect): boolean {
  const [left, right] = [Math.max(box.left, edge.left), Math.min(box.right, edge.right)];
  const y = (Math.max(box.top, edge.top) + Math.min(box.bottom, edge.bottom)) / 2;
  return [left + 1, (left + right) / 2, right - 1].some((x) => {
    const over = document.elementFromPoint(x, y);
    return over !== null && !over.contains(element) && !element.contains(over);
  });
}

/** Takes away what axe holds for an image behind the text but covers none of it: drawings over the text, such as the
 *  frame of a tab, and the line of one pixel along an edge that a gradient draws. Returns what brings it back. */
function plain(): () => void {
  const lines = [...document.querySelectorAll<HTMLElement>("body *")].filter((element) => {
    const { backgroundImage, backgroundSize } = getComputedStyle(element);
    return backgroundImage.includes("gradient") && /^100% 1px(, auto)?$/.test(backgroundSize);
  });
  const before = lines.map((element) => element.style.backgroundImage);
  for (const element of lines) element.style.backgroundImage = "none";
  const drawings = document.createElement("style");
  drawings.textContent = "svg { visibility: hidden !important; }";
  document.head.append(drawings);
  return () => {
    drawings.remove();
    lines.forEach((element, i) => (element.style.backgroundImage = before[i]));
  };
}

/** The colors of the theme that are known to be too pale, as the browser writes them. */
function gapColors(): Set<string> {
  const probe = document.createElement("span");
  document.body.append(probe);
  const colors = GAPS.filter(({ theme, of }) => of === "text" && theme === document.documentElement.dataset.theme).map(({ color }) => {
    probe.style.color = `var(${color})`;
    return getComputedStyle(probe).color;
  });
  probe.remove();
  return new Set(colors);
}
