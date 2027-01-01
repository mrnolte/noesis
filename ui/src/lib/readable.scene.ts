// The check of the text in the scenes finds what it is there for.

import { beforeEach, expect, test } from "vitest";
import { unreadable } from "./readable";
import { setTheme, target } from "./scene";

let app: HTMLElement;
beforeEach(() => {
  setTheme("light");
  app = target();
});

test("a_pale_text_fails_the_scene", async () => {
  app.innerHTML = `<p style="color: #777; background: #fff">Pale</p><p style="color: #000; background: #fff">Dark</p>`;
  expect(await unreadable("made-up")).toEqual([expect.stringMatching(/“Pale”: #777777 on #ffffff has 4\.47:1/)]);
});

test("a_letter_a_sign_and_a_title_need_the_contrast_of_text", async () => {
  app.innerHTML = `<p style="color: #888; background: #fff">C</p><p style="color: #888; background: #fff">✓</p><h1 style="font-size: 40px; color: #888; background: #fff">Title</h1>`;
  expect(await unreadable("made-up")).toHaveLength(3);
});

test("a_text_that_fades_counts_as_it_looks", async () => {
  app.innerHTML = `<div style="background: #fff"><p style="color: #000; opacity: 0.4">Faded</p></div>`;
  expect(await unreadable("made-up")).toEqual([expect.stringContaining("“Faded”: #999999 on #ffffff")]);
});

/** Text that is judged, so that what is said is only of the other. */
const JUDGED = `<p style="color: #000; background: #fff; position: relative; z-index: 1">Judged</p>`;
const COVERED = `${JUDGED}<div class="page" style="background: #fff"><p style="color: #000">Below</p></div><div style="position: absolute; inset: 0"></div>`;

test("a_text_that_cannot_be_judged_fails_the_scene", async () => {
  app.innerHTML = `${JUDGED}<p style="color: #000; background: linear-gradient(#fff, #000)">On a gradient</p>`;
  expect(await unreadable("made-up")).toEqual([expect.stringContaining("“On a gradient”: cannot be judged (bgGradient)")]);
  app.innerHTML = COVERED;
  expect(await unreadable("made-up")).toEqual([expect.stringContaining("“Below”: cannot be judged (bgOverlap)")]);
});

test("an_exception_holds_for_its_scene_and_must_have_a_hit", async () => {
  const exceptions = [{ scene: "made-", within: ".page", reason: "bgOverlap", why: "covered" }];
  app.innerHTML = COVERED;
  expect(await unreadable("made-up", exceptions)).toEqual([]);
  expect(await unreadable("other", exceptions)).toHaveLength(1);
  // What cannot be judged for another reason is new, and fails.
  app.innerHTML = `${JUDGED}<div class="page" style="color: #000; background: linear-gradient(#fff, #000)">On a gradient</div>`;
  expect(await unreadable("made-up", exceptions)).toEqual([
    expect.stringContaining("“On a gradient”: cannot be judged (bgGradient)"),
    "no text in .page needs the exception: covered",
  ]);
  app.innerHTML = `<div class="page" style="background: #fff; color: #000">Uncovered</div>`;
  expect(await unreadable("made-up", exceptions)).toEqual(["no text in .page needs the exception: covered"]);
});

test("a_source_text_beneath_what_floats_over_it_is_judged_without_that", async () => {
  const source = (color: string, pill = "#000", over = "", line = "cm-line", left = 20) =>
    `${JUDGED}<div style="position: relative; background: #fff">
      <div class="over" style="position: absolute; top: 0; left: ${left}px; z-index: 1; width: 60px; height: 20px; background: #fff; color: ${pill}">7</div>
      <div class="${line}" style="line-height: 20px"><span style="color: ${color}">A line of the text</span></div><div class="cm-line"></div>${over}</div>`;
  app.innerHTML = source("#000");
  expect(await unreadable("made-up")).toEqual([]);
  expect(getComputedStyle(app.querySelector(".over")!).display, "there again").toBe("block");
  app.innerHTML = source("#777");
  expect(await unreadable("made-up"), "a pale text").toEqual([expect.stringMatching(/“A line of the text”: #777777 on #ffffff has 4\.47:1/)]);
  app.innerHTML = source("#000", "#777");
  expect(await unreadable("made-up"), "what floats is pale").toEqual([expect.stringMatching(/“7”: #777777 on #ffffff has 4\.47:1/)]);
  app.innerHTML = source("#000", "#000", `<div style="position: absolute; inset: 0; z-index: 0"></div>`);
  expect(await unreadable("made-up"), "something else covers it too").toEqual([expect.stringContaining("“A line of the text”: cannot be judged (bgOverlap)")]);
  app.innerHTML = source("#000", "#000", "", "row");
  expect(await unreadable("made-up"), "no line of a source text").toEqual([expect.stringContaining("“A line of the text”: cannot be judged (bgOverlap)")]);
  app.innerHTML = source("#000", "#000", "", "cm-line", 0);
  expect(await unreadable("made-up"), "what floats covers the start of the line").toEqual([expect.stringContaining("“A line of the text”: cannot be judged (bgOverlap)")]);
});

test("a_text_a_scrolling_list_cuts_off_needs_no_exception", async () => {
  const list = (height: number, over = "") =>
    `${JUDGED}<div style="background: #fff; color: #000; font-size: 16px; line-height: 30px">
      <div style="overflow: auto; height: ${height}px"><div>One</div><div>Two</div><div>Three</div>${over}</div></div>`;
  // Whether the edge meets a row or lies between two depends on the font.
  for (const height of [60, 75]) {
    app.innerHTML = list(height);
    expect(await unreadable("made-up"), `${height} px`).toEqual([]);
  }
  // One at the edge that something else covers is still told.
  app.innerHTML = `<div style="position: relative">${list(75)}<div style="position: absolute; bottom: 0; height: 20px; width: 60%; background: #eee"></div></div>`;
  expect(await unreadable("made-up")).toEqual([expect.stringContaining("“Three”: cannot be judged (elmPartiallyObscured)")]);
  // A text beyond its own ground, whole in the list, is still told.
  app.innerHTML = list(150, `<div style="width: 90px; white-space: nowrap; background: #eee">Beyond its ground</div>`);
  expect(await unreadable("made-up")).toEqual([expect.stringContaining("“Beyond its ground”: cannot be judged (elmPartiallyObscured)")]);
});

test("a_scene_without_a_text_that_was_judged_fails", async () => {
  app.innerHTML = `<div style="width: 20px; height: 20px; background: #888"></div>`;
  expect(await unreadable("made-up")).toEqual(["no text was judged"]);
  expect(await unreadable("made-up", [], ["made-"])).toEqual([]);
  // Text out of view is none that was judged.
  app.innerHTML = `<p style="visibility: hidden">Hidden</p>`;
  expect(await unreadable("made-up")).toEqual(["no text was judged"]);
  // A scene that has text needs no exception.
  app.innerHTML = `<p style="color: #000; background: #fff">Dark</p>`;
  expect(await unreadable("made-up", [], ["made-"])).toEqual(["text was judged, so the scene needs no exception: made-"]);
});
