// What the components say to screen readers, read from their sources: also where no scene shows them.

import { expect, test } from "vitest";
import { children, parsed, uiSources } from "../../scripts/user-text.mjs";

type Node = any;

/** Components that draw a picture and no text. */
const PICTURES = new Set(["Lock", "Logo", "Plus", "Warning"]);
/** Elements without a role of their own: a name on them is not read out. */
const WITHOUT_ROLE = new Set(["div", "p", "span"]);

const attribute = (node: Node, name: string): boolean =>
  node.attributes.some((a: Node) => (a.type === "Attribute" && a.name === name) || (a.type === "SpreadAttribute" && a.expression.name === name));

/** Whether what stands in `node` may show text. */
function mayShowText(node: Node): boolean {
  let found = false;
  const walk = (child: Node) => {
    if (child.type === "Text") found ||= child.data.trim() !== "";
    else if (child.type === "ExpressionTag" || child.type === "RenderTag") found = true;
    else if (child.type === "Component") found ||= !PICTURES.has(child.name);
    else if (child.type === "Fragment" || child.fragment || child.type.endsWith("Block")) fragments(child, walk);
  };
  fragments(node, walk);
  return found;
}

/** Visits the children of `node` that show: of an element its content, of a block each branch. */
function fragments(node: Node, visit: (child: Node) => void) {
  for (const part of node.type === "Fragment" ? [node] : [node.fragment, node.consequent, node.alternate, node.body, node.fallback]) part?.nodes?.forEach(visit);
}

/** The lines of `files` with an element that `wrong` finds something at. */
function elements(files: Map<string, string>, wrong: (node: Node) => string | null): string[] {
  const out: string[] = [];
  for (const [file, text] of files) {
    if (!file.endsWith(".svelte")) continue;
    const walk = (node: Node) => {
      const what = node.type === "RegularElement" ? wrong(node) : null;
      if (what) out.push(`${file}:${text.slice(0, node.start).split("\n").length}: ${what}`);
      children(node, walk);
    };
    walk(parsed(file, text).ast.fragment);
  }
  return out;
}

const namesWithoutRole = (node: Node) => (WITHOUT_ROLE.has(node.name) && attribute(node, "aria-label") && !attribute(node, "role") ? `a name on a ${node.name} without a role` : null);

const namelessButton = (node: Node) => {
  if (node.name !== "button" || mayShowText(node)) return null;
  const missing = [!attribute(node, "aria-label") && "name", !attribute(node, "title") && !attribute(node, "data-tip") && "tooltip"].filter(Boolean);
  return missing.length > 0 ? `a button without ${missing.join(" and ")}` : null;
};

test("what_is_not_said_is_found_in_a_component", () => {
  const made = (text: string) => new Map([["Made.svelte", text]]);
  expect(elements(made(`<span aria-label="Locked"></span>\n<div role="img" aria-label="Locked"></div>`), namesWithoutRole)).toEqual(["Made.svelte:1: a name on a span without a role"]);
  expect(elements(made(`<button><b>{@html x}</b></button>`), namelessButton)).toEqual(["Made.svelte:1: a button without name and tooltip"]);
  expect(elements(made(`{#if a}<button aria-label="A"><Plus /></button>{/if}`), namelessButton)).toEqual(["Made.svelte:1: a button without tooltip"]);
  expect(elements(made(`<button>{#if a}{t("b")}{/if}</button><button><Prose /></button><button>B</button><button {title} aria-label={l}></button>`), namelessButton)).toEqual([]);
});

test("every_name_stands_where_it_is_read_out", () => {
  expect(elements(uiSources(), namesWithoutRole)).toEqual([]);
});

test("every_button_of_the_sources_without_text_has_a_name_and_a_tooltip", () => {
  expect(elements(uiSources(), namelessButton)).toEqual([]);
});
