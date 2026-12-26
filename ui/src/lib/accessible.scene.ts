// The check of the rules in the scenes finds what it is there for.

import { beforeEach, expect, test } from "vitest";
import { inaccessible } from "./accessible";
import { setTheme, target } from "./scene";

let app: HTMLElement;
beforeEach(() => {
  setTheme("light");
  app = target();
});

test("every_scene_keeps_the_accessibility_rules", async () => {
  app.innerHTML = `<div role="tree" aria-label="Classes"><p>Machine</p><button>Asset</button></div>`;
  expect(await inaccessible("made-up", [])).toEqual([expect.stringMatching(/^aria-required-children: .*Classes/)]);
  app.innerHTML = `<div role="tree" aria-label="Classes"><div role="treeitem">Machine</div></div>`;
  expect(await inaccessible("made-up", [])).toEqual([]);
});

test("a_known_violation_that_is_gone_must_go", async () => {
  const known = [{ rule: "aria-required-children", element: ".tree", scenes: /^made-/, why: "made up" }];
  const wrong = `<div class="tree" role="tree" aria-label="Classes" style="font-size: 30px"><button style="font: inherit">Asset</button></div>`;
  app.innerHTML = wrong;
  expect(await inaccessible("made-up", known)).toEqual([]);
  // It holds for its scenes, its elements and its rule only.
  expect(await inaccessible("other", known)).toHaveLength(1);
  app.innerHTML = `${wrong}<div role="tree" aria-label="Files" style="font-size: 30px"><button style="font: inherit">Asset</button></div>`;
  expect(await inaccessible("made-up", known)).toEqual([expect.stringContaining("Files")]);
  app.innerHTML = `<div class="tree" role="tree" aria-label="Classes"><div role="treeitem">Asset</div></div>`;
  expect(await inaccessible("made-up", known)).toEqual(["aria-required-children: nothing breaks it any more at .tree"]);
});

test("one_more_than_is_known_fails_the_scene", async () => {
  const small = `<button class="small" style="width: 12px; height: 12px; padding: 0; border: 0">A</button>`;
  const known = [{ rule: "target-size", element: ".small", scenes: /^made-/, counts: { "made-up": 2 }, why: "made up" }];
  const buttons = (count: number) => (app.innerHTML = `<div style="display: flex">${small.repeat(count)}</div>`);
  buttons(2);
  expect(await inaccessible("made-up-light-de", known)).toEqual([]);
  buttons(3);
  expect(await inaccessible("made-up-light-de", known)).toEqual(["target-size: 3 at .small, known are 2"]);
  // A scene nobody counted for.
  expect(await inaccessible("made-other-dark", known)).toEqual(["target-size: 3 at .small, known are none"]);
});

test("a_small_button_beside_another_fails_the_scene", async () => {
  const small = `<button style="width: 12px; height: 12px; padding: 0; border: 0">A</button>`;
  app.innerHTML = `<div style="display: flex">${small}${small}</div>`;
  expect(await inaccessible("made-up", [])).toEqual([expect.stringMatching(/^target-size/), expect.stringMatching(/^target-size/)]);
});

test("every_button_without_text_has_a_name_and_a_short_tooltip", async () => {
  const button = (attributes: string, content = "<svg></svg>") => `<button style="width: 40px; height: 40px" ${attributes}>${content}</button>`;
  const rules = async (html: string) => {
    app.innerHTML = html;
    return (await inaccessible("made-up", [])).map((problem) => problem.split(":")[0]).filter((rule) => rule !== "button-name");
  };
  expect(await rules(button(`aria-label="Close" title="Close (Esc)"`))).toEqual([]);
  expect(await rules(button(`aria-label="Close" title="Close All the Tabs Now (Ctrl+Shift+F4)"`))).toEqual([]);
  expect(await rules(button("", "Close"))).toEqual([]);
  expect(await rules(button(`title="Close"`))).toEqual(["button-without-name"]);
  expect(await rules(button(`aria-label="Close"`))).toEqual(["button-without-tooltip"]);
  // A tooltip shown once has moved to `data-tip`; the letter of a kind is a picture.
  expect(await rules(button(`aria-label="Close" data-tip="Close"`))).toEqual([]);
  expect(await rules(button("", `<span class="kb">C</span>`))).toEqual(["button-without-name", "button-without-tooltip"]);
  expect(await rules(button(`aria-label="Close" title="Close All the Tabs Right Now"`))).toEqual(["tooltip-too-long"]);
  expect(await rules(button(`aria-label="Close" title="Close Ctrl+F4"`))).toEqual(["keys-outside-parentheses"]);
});
