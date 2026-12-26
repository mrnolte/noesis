// Whether a scene can be used without seeing it and without a mouse: the rules of WCAG 2.0 to 2.2, A and AA, that a tool
// can judge (`readable.ts` has those of the contrast), and that every button without text has a name and a tooltip.
// Not looked at: whether a name says the right thing, and what only shows in motion or after a key.

import axe, { type RunOptions } from "axe-core";

/** What breaks a rule and stays for now. One without a hit in one of its scenes is a mistake, so none outlives its
 *  repair; whatever else breaks the rule fails. */
export interface Known {
  /** The rule of axe, or one of ours (`BUTTON_RULES`). */
  rule: string;
  /** The elements that break it, as they are, not what they stand in. */
  element: string;
  /** The names of the scenes, all of which have it. */
  scenes: RegExp;
  /** How many elements break it, by the scene without its look (`sceneOf`): the same number in every look, so that one more
   *  fails too. Without it any number. */
  counts?: Record<string, number>;
  why: string;
}

/** The scene of the picture `name`: its name without theme and language. */
export const sceneOf = (name: string): string => name.replace(/-(?:dark|light)(?:-de)?$/, "");

/** What a button without text needs. */
const BUTTON_RULES = {
  name: "button-without-name",
  tooltip: "button-without-tooltip",
  long: "tooltip-too-long",
  keys: "keys-outside-parentheses",
} as const;

const LANGUAGE = /^tool-language-/;
/** The scenes with the tools of a view: its tabs, its line of the IRI. */
const VIEWS = /^(editor-window|project-window|property-characteristics)-/;

export const KNOWN: readonly Known[] = [
  { rule: "aria-required-children", element: ".tree[role=tree]", scenes: /^tool-(problems|language)-/, why: "a tree in a tree: the list inside says it is one too" },
  { rule: "aria-required-children", element: ".viewport[role=tree]", scenes: /^tool-(problems|language)-(dark|light)/, why: "the groups are buttons, not items of the tree" },
  { rule: "aria-required-children", element: ".viewport[role=tree]", scenes: /^project-window-/, why: "the heads of the columns are rows of a table that is none" },
  { rule: "aria-required-parent", element: ".ann-head, .tr.th", scenes: /^project-window-/, why: "the same rows, in no table" },
  { rule: "aria-required-children", element: ".kv[role=table], .lang[role=table]", scenes: /^project-window-/, why: "the tables of the metrics lack their rows" },
  { rule: "aria-required-parent", element: ".lang > [role]", scenes: /^project-window-/, why: "the cells of the same tables" },
  { rule: "aria-required-children", element: ".tstrip[role=tablist]", scenes: VIEWS, why: "the buttons that close and unpin a tab stand between the tabs" },
  { rule: "aria-required-children", element: ".menu-pop[role=menu]", scenes: /^menu-/, why: "the button that forgets a project stands between the entries" },
  { rule: "label-content-name-mismatch", element: ".pick", scenes: /^(new-entity-|dialog-new-entity$)/, why: "its name hides which ontology is chosen" },
  { rule: "label-content-name-mismatch", element: ".fb[role=button]", scenes: /^(editor|project)-window-/, why: "its name hides what the field holds" },
  { rule: "label-content-name-mismatch", element: "[data-tool-button]", scenes: /^project-window-/, why: "no mistake: the letter is a picture, which screen readers skip" },
  { rule: "target-size", element: ".ib.sm:not(.keep)", scenes: /^(editor-window|project-window|property-characteristics|tool-language|settings-(annotations|files|namespaces|rendering|sources|unchecked))-/, counts: { "editor-window": 4, "property-characteristics": 4, "project-window": 4, "settings-annotations": 2, "settings-files": 2, "settings-namespaces": 5, "settings-rendering": 26, "settings-sources": 11, "settings-unchecked": 2, "tool-language": 2, "tool-language-profile": 2 }, why: "smaller than 24 px, side by side" },
  { rule: "target-size", element: ".ib.sm.keep, .chip.link, .pill.tag", scenes: /^project-window-/, counts: { "project-window": 4 }, why: "smaller than 24 px, close to others" },
  { rule: "target-size", element: ".tchev", scenes: /^(project|tool)-window-/, counts: { "project-window": 7, "tool-window-classes": 3, "tool-window-project": 3 }, why: "smaller than 24 px, beside the row, which opens it too" },
  { rule: "target-size", element: ".ont, .rm", scenes: /^editor-window-/, counts: { "editor-window": 3 }, why: "smaller than 24 px, side by side" },
  { rule: "target-size", element: ".fx", scenes: LANGUAGE, counts: { "tool-language": 1, "tool-language-profile": 1 }, why: "smaller than 24 px, close to others" },
  { rule: "target-size", element: ".file", scenes: /^fix-preview-/, counts: { "fix-preview": 2, "fix-preview-warned": 2 }, why: "smaller than 24 px, one below the other" },
  { rule: "target-size", element: ".fix", scenes: /^problem-area-(dark|light)/, counts: { "problem-area": 4 }, why: "smaller than 24 px, one below the other" },
  { rule: "target-size", element: ".act", scenes: /^settings-elsewhere-.*-de$/, counts: { "settings-elsewhere": 1 }, why: "smaller than 24 px, close to others, where German wraps the line" },
  { rule: "aria-required-children", element: ".list[role=list]", scenes: /^dialog-shortcuts$/, why: "the headings stand between the entries" },
  { rule: "scrollable-region-focusable", element: ".list[role=list]", scenes: /^dialog-shortcuts$/, why: "only some browsers let the keys scroll it" },
  { rule: BUTTON_RULES.long, element: ".ib.keep", scenes: /^(editor-window|project-window|property-characteristics)-(dark|light)$/, why: "says what unpinning does, in English" },
  { rule: BUTTON_RULES.long, element: ".ib[aria-pressed]:not(.keep)", scenes: /^(tool-problems|project-window|tool-language)-/, why: "the filter by the tabs, and which axioms count" },
  { rule: BUTTON_RULES.long, element: ".mx, .forget", scenes: /^(menu|welcome-window)-(dark|light)-de$/, why: "six words in German only" },
  { rule: BUTTON_RULES.tooltip, element: ".fb[role=button]", scenes: /^project-window-/, why: "an empty field shows only its frame" },
];

const OPTIONS: RunOptions = {
  runOnly: ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"],
  // Off unless asked for.
  rules: { "color-contrast": { enabled: false }, "target-size": { enabled: true } },
  resultTypes: ["violations", "incomplete"],
  elementRef: true,
};

interface Break {
  rule: string;
  element: Element;
  what: string;
}

/** The most words of a tooltip, its keys not counted. */
const WORDS = 5;
/** Keys as a tooltip shows them, on every system and in every language of the app. */
const KEYS = /\b(?:Ctrl|Strg|Alt|Shift|Umschalt|Esc|Del|Entf|F\d{1,2})\b|[⌘⌥⇧⌃⎋⌦]/u;

/** What the buttons of `root` that show no text lack. Letters that stand for a picture (`.kb`) are no text. */
export function buttonBreaks(root: ParentNode): Break[] {
  const out: Break[] = [];
  for (const button of root.querySelectorAll<HTMLElement>("button, [role=button]")) {
    if (!button.checkVisibility() || button.closest("[inert]")) continue;
    const bare = button.cloneNode(true) as HTMLElement;
    for (const picture of bare.querySelectorAll(".kb, svg, img")) picture.remove();
    if (/[\p{L}\p{N}]/u.test(bare.textContent ?? "")) continue;
    if (!button.getAttribute("aria-label")?.trim()) out.push({ rule: BUTTON_RULES.name, element: button, what: "no aria-label" });
    const tip = button.getAttribute("title") ?? button.getAttribute("data-tip") ?? "";
    if (tip.trim() === "") {
      out.push({ rule: BUTTON_RULES.tooltip, element: button, what: "no tooltip" });
      continue;
    }
    const said = tip.replace(/\s*\([^()]*\)\s*$/, "");
    const words = said.split(/\s+/).filter((word) => /[\p{L}\p{N}]/u.test(word)).length;
    if (words > WORDS) out.push({ rule: BUTTON_RULES.long, element: button, what: `${words} words: ${tip}` });
    if (KEYS.test(said)) out.push({ rule: BUTTON_RULES.keys, element: button, what: tip });
  }
  return out;
}

/** What breaks the rules on the page, in words, without what is known of the scene `scene` (the name of its picture),
 *  and what is known but gone. */
export async function inaccessible(scene: string, known: readonly Known[] = KNOWN): Promise<string[]> {
  const result = await axe.run(document, OPTIONS);
  const breaks: Break[] = [...result.violations, ...result.incomplete].flatMap(({ id, nodes }) =>
    nodes.map((node) => {
      if (!node.element) throw new Error(`${scene}: no element for ${node.html}`);
      return { rule: id, element: node.element, what: [...node.any, ...node.all, ...node.none].map((check) => check.message).join("; ") };
    }),
  );
  breaks.push(...buttonBreaks(document));
  const here = known.filter((one) => one.scenes.test(scene));
  const hit = new Map<Known, number>();
  const problems: string[] = [];
  for (const { rule, element, what } of breaks) {
    const of = here.find((one) => one.rule === rule && element.matches(one.element));
    if (of) hit.set(of, (hit.get(of) ?? 0) + 1);
    else problems.push(`${rule}: ${(element.cloneNode(false) as Element).outerHTML.replace(/ (?:style|class)="[^"]*"/g, "")} .${[...element.classList].join(".")}: ${what}`);
  }
  for (const one of here) {
    const count = hit.get(one) ?? 0;
    const expected = one.counts?.[sceneOf(scene)];
    if (count === 0) problems.push(`${one.rule}: nothing breaks it any more at ${one.element}`);
    else if (one.counts && count !== expected) problems.push(`${one.rule}: ${count} at ${one.element}, known are ${expected ?? "none"}`);
  }
  return problems;
}
