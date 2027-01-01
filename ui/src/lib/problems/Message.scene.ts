// Names of entities with marks that turn the writing direction: only the name turns, not the rest of the sentence.

import { expect, test } from "vitest";
import { entity as token } from "../fixtures";
import { EntityNames, endNames, showNames } from "../names.svelte";
import Tokens from "../row/Tokens.svelte";
import { LOOKS, MFG, mockApp, mounted } from "../scene";
import Message from "./Message.svelte";

const IRI = `${MFG}Turned`;
/** Right-to-left override without its end. */
const LABEL = "\u202Eabc";

/** Where the character `at` of the text node `node` is drawn. */
function left(node: Node, at: number): number {
  const range = document.createRange();
  range.setStart(node, at);
  range.setEnd(node, at + 1);
  return range.getBoundingClientRect().left;
}

test("a_name_with_marks_of_direction_leaves_the_sentence_alone", async () => {
  mockApp(LOOKS[0], (cmd, args) =>
    cmd === "entity_names" ? { revision: 4, settled: true, names: (args.iris as string[]).map((short) => ({ text: LABEL, short, shared: null, own: true })) } : null,
  );
  const names = new EntityNames();
  showNames(names);
  await names.load([IRI]);
  /** The text after the name reads from left to right, and copying gives what is there. */
  const reads = async (whole: string, after: string) => {
    const app = document.getElementById("app")!;
    await expect.poll(() => app.textContent?.trim()).toBe(whole);
    const texts = document.createTreeWalker(app, NodeFilter.SHOW_TEXT);
    let last: Node | null = null;
    while (texts.nextNode()) if (texts.currentNode.nodeValue?.includes(after)) last = texts.currentNode;
    const start = last!.nodeValue!.indexOf(after);
    expect(left(last!, start)).toBeLessThan(left(last!, start + after.length - 1));
    // The name itself is turned.
    const name = document.createTreeWalker(app.querySelector(".ref")!, NodeFilter.SHOW_TEXT).nextNode()!;
    expect(left(name, 1)).toBeGreaterThan(left(name, 3));
  };
  await mounted(Message, { text: [{ type: "Entity", value: IRI }, { type: "Text", value: " is wrong" }] }, () => reads(`${LABEL} is wrong`, "wrong"));
  await mounted(Tokens, { tokens: [token("mfg:Turned", IRI), { type: "Space", text: " " }, { type: "Keyword", text: "SubClassOf" }] }, () => reads(`${LABEL} SubClassOf`, "SubClassOf"));
  endNames(names);
});
