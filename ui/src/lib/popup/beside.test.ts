// Beside a context popup stands at most one preview: what a reference in it leads to, or what a quick fix changes. It
// belongs to what the pointer rests on or the keys chose, takes no late answer, and Escape closes it before the popup.

import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { flushSync, tick } from "svelte";
import { afterEach, beforeEach, expect, it } from "vitest";
import type { Diagnostic, QuickFixPreview, ReferenceView, TokenDto } from "../api/bindings";
import { foreign } from "../i18n/i18n.svelte";
import { uiSettings } from "../settings.svelte";
import { Workspace } from "../shell/workspace.svelte";
import { cleanUp, mountTest, uiSettingsOf, until } from "../../test/helpers";
import { reactive } from "../../test/state.svelte";
import { clearAnswers } from "./answers";
import ContextPopup from "./ContextPopup.svelte";
import { Hover } from "./hover.svelte";
import { forgetLinks } from "./links";

const OPEN_DELAY = 30;
const CLOSE_DELAY = 20;

let ws: Workspace | null = null;
let detach: (() => void) | null = null;
beforeEach(() => {
  uiSettings.current = uiSettingsOf({ hoverOpenMs: OPEN_DELAY, hoverCloseMs: CLOSE_DELAY });
});
afterEach(async () => {
  detach?.();
  detach = null;
  await cleanUp({ afterUnmount: () => ws?.stop() });
  ws = null;
  clearAnswers();
  forgetLinks();
});

const entity = (iri: string): TokenDto => ({ type: "Entity", kind: "Class", iri, text: iri });
/** The popup of `iri`, whose axioms name B and C. */
const view = (iri: string): ReferenceView => ({
  revision: 4,
  partial: false,
  iri,
  name: iri,
  shown: { text: `Name of ${iri}`, source: foreign(""), ambiguous: null },
  kinds: ["Class"],
  declared_in: null,
  editable: false,
  imported_from: null,
  deprecated: false,
  annotations: [],
  axioms: iri === "urn:a" ? [{ group: foreign("SubClass Of"), tokens: [entity("urn:b"), entity("urn:c"), entity("urn:a")] }] : [{ group: foreign("SubClass Of"), tokens: [entity("urn:d")] }],
  more_axioms: 0,
  usages: 0,
  namespace: "urn:",
  paths: [],
});
const preview = (key: string, changes = true): QuickFixPreview => ({
  key: `p-${key}`,
  files: [],
  label: foreign("Fix"),
  added: changes ? [{ tokens: [{ type: "Keyword", text: `added by ${key}` }], depth: 0 }] : [],
  removed: [],
  other: [],
  warnings: [],
  confirm: false,
});
const problem = (id: string, keys: string[]): Diagnostic => ({
  id,
  rule: `rule.${id}`,
  severity: "Warning",
  locations: [],
  message: { id: "problem-deprecated", args: { entity: { type: "Entity", value: "urn:b" } } },
  detail: null,
  related: [],
  suppressible: true,
  fixes: keys.map((key) => ({ title: foreign(`Fix ${key}`), kind: { type: "Change", components: 1 }, key, name: key })),
});

const pause = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
async function settle(ms = 5) {
  await pause(ms);
  await tick();
  flushSync();
}
const rested = () => settle(OPEN_DELAY + 25);

/** The popup of a window whose core answers `found` for problems; `answer` first, `undefined` leaves it to the rest. */
function open({ found = [], answer = () => undefined, settings = true }: { found?: Diagnostic[]; answer?: (cmd: string, args: Record<string, unknown>) => unknown; settings?: boolean } = {}) {
  mockWindows("main");
  mockIPC(
    (cmd, args) => {
      const own = answer(cmd, (args ?? {}) as Record<string, unknown>);
      if (own !== undefined) return own;
      if (cmd === "view_reference") return view((args as { iri: string }).iri);
      if (cmd === "diagnostics_by_id") return found;
      if (cmd === "preview_quick_fix") return preview((args as { fix: string }).fix);
      return null;
    },
    { shouldMockEvents: true },
  );
  ws = new Workspace();
  ws.project = { revision: 4, root: "/p", documents: [], current: null, name: "p", has_settings: settings };
  const hover = new Hover(() => {});
  detach = hover.attach(document);
  const row = document.createElement("button");
  row.textContent = "row";
  document.body.append(row);
  row.focus();
  const props = reactive({ hover, ws, revision: 4, tagClass: () => "o-1" });
  mountTest(ContextPopup, { target: document.body, props });
  return { hover, row, props };
}

const main = () => document.querySelector<HTMLElement>(".gpop");
const beside = () => document.querySelector<HTMLElement>(".spop");
const inPopup = (selector: string) => {
  const element = main()?.querySelector<HTMLElement>(selector);
  if (!element) throw new Error(`no ${selector} in the popup`);
  return element;
};
let at = 0;
/** The pointer goes to `element`; `resting`, the element came under it instead. */
const enter = (element: Element, resting = false) => {
  if (!resting) at++;
  element.dispatchEvent(new PointerEvent("pointerover", { bubbles: true, clientX: at }));
  element.dispatchEvent(new PointerEvent("pointerenter", { clientX: at }));
  element.dispatchEvent(new PointerEvent("pointermove", { bubbles: true, clientX: at }));
};
const leave = (element: Element, to: Element | null = null) => {
  element.dispatchEvent(new PointerEvent("pointerout", { bubbles: true, relatedTarget: to }));
  element.dispatchEvent(new PointerEvent("pointerleave", { relatedTarget: to }));
};
const press = async (key: string, more: KeyboardEventInit = {}) => {
  const event = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...more });
  (document.activeElement ?? document.body).dispatchEvent(event);
  await settle();
  return event;
};
const fix = (n: number) => main()!.querySelectorAll<HTMLElement>(".fix")[n];

/** The pinned popup with the problem `d1` and the fixes `keys`. */
async function pinned(keys: string[], more: Parameters<typeof open>[0] = {}) {
  const opened = open({ found: [problem("d1", keys)], ...more });
  opened.hover.pin(opened.row, { type: "problem", problems: ["d1"] });
  await until(() => main()?.querySelector(".pa") != null);
  await settle();
  return opened;
}
/** The popup of A under the pointer. */
async function hovered() {
  const opened = open();
  opened.hover.showAt(opened.row, { type: "entity", iri: "urn:a" });
  await until(() => main() !== null);
  opened.hover.enterPopup();
  await settle();
  return opened;
}

it("a_reference_in_a_popup_previews_beside_it", async () => {
  await hovered();
  enter(inPopup('[data-ref="urn:b"]'));
  expect(beside()).toBeNull();
  await rested();
  expect(beside()?.textContent).toContain("Name of urn:b");
  expect(main()?.textContent).toContain("Name of urn:a");
  // The next takes its place: one at most.
  leave(inPopup('[data-ref="urn:b"]'));
  enter(inPopup('[data-ref="urn:c"]'));
  await rested();
  expect(document.querySelectorAll(".spop")).toHaveLength(1);
  expect(beside()?.textContent).toContain("Name of urn:c");
});

it("a_popup_previews_nothing_for_what_it_shows_itself", async () => {
  await hovered();
  for (const own of [inPopup(".pop-name"), inPopup(".pop-iri .ref"), inPopup('[data-ref="urn:a"]')]) {
    enter(own);
    await rested();
    expect(beside()).toBeNull();
    leave(own);
  }
});

it("nothing_opens_from_the_preview_and_a_click_in_it_shows_there", async () => {
  const { hover } = await hovered();
  enter(inPopup('[data-ref="urn:b"]'));
  await rested();
  // The pointer may go into the preview: both stay.
  leave(inPopup('[data-ref="urn:b"]'), beside());
  hover.leavePopup();
  enter(beside()!);
  await settle(CLOSE_DELAY + 25);
  expect(beside()?.textContent).toContain("Name of urn:b");
  const inside = beside()!.querySelector<HTMLElement>('[data-ref="urn:d"]')!;
  enter(inside);
  await rested();
  expect(document.querySelectorAll(".spop")).toHaveLength(1);
  expect(beside()?.textContent).toContain("Name of urn:b");
  inside.click();
  await settle(20);
  expect(main()?.textContent).toContain("Name of urn:d");
  expect(beside()).toBeNull();
  expect(hover.history).toEqual([{ type: "entity", iri: "urn:a" }]);
});

it("the_preview_of_a_fix_opens_beside_the_popup", async () => {
  await pinned(["one", "two"]);
  enter(fix(1));
  await rested();
  expect(beside()?.textContent).toContain("added by two");
  expect(main()?.textContent).not.toContain("added by");
  // Only while the pointer is on it, or on the preview.
  leave(fix(1));
  await settle(CLOSE_DELAY + 25);
  expect(beside()).toBeNull();
  // A reference beside a fix: still one.
  enter(fix(0));
  await rested();
  leave(fix(0));
  enter(inPopup('.pa [data-ref="urn:b"]'));
  await rested();
  expect(document.querySelectorAll(".spop")).toHaveLength(1);
  expect(beside()?.textContent).toContain("Name of urn:b");
});

it("a_name_in_the_title_of_a_fix_is_part_of_its_button", async () => {
  const applied: unknown[] = [];
  const named = problem("d1", ["one"]);
  named.fixes[0].title = { id: "problem-deprecated", args: { entity: { type: "Entity", value: "urn:b" } } };
  const { hover } = await pinned([], {
    found: [named],
    answer: (cmd, args) => {
      if (cmd === "apply_quick_fix") applied.push(args.fix);
    },
  });
  expect(fix(0).querySelector("[data-ref], [data-href], [data-file], [tabindex], [title]")).toBeNull();
  const name = fix(0).querySelector<HTMLElement>(".ref")!;
  expect(name.textContent).toBe("<urn:b>");
  enter(name);
  enter(fix(0));
  await rested();
  expect(beside()?.textContent).toContain("added by one");
  name.click();
  await until(() => applied.length > 0);
  expect(applied).toEqual(["one"]);
  expect(hover.target).toBeNull();
});

it("the_preview_of_another_fix_goes_with_the_choice", async () => {
  const asks = problem("d1", ["one", "two", "three"]);
  asks.fixes[1].kind = { type: "Navigate", location: { file: "/p/a.ttl", line: 1, column: 1, range: null, doc: null, axiom: null, anchor: null, view: null } };
  await pinned([], { found: [asks] });
  const more = inPopup(".mf");
  // One that jumps, and „More“: neither has a preview; that of the first would say what Enter does not do.
  for (const open of [false, true]) {
    if (open) {
      more.click();
      await settle();
    }
    const next = open ? fix(1) : more;
    enter(fix(0));
    await rested();
    expect(beside()?.textContent).toContain("added by one");
    leave(fix(0), next);
    enter(next);
    await settle(0);
    expect(main()!.querySelector(".sel")).toBe(next);
    expect(beside()).toBeNull();
    leave(next);
  }
  // One with a preview of its own, while the pointer has not rested on it yet.
  enter(fix(0));
  await rested();
  leave(fix(0), fix(2));
  enter(fix(2));
  await settle(0);
  expect(beside()).toBeNull();
  await rested();
  expect(beside()?.textContent).toContain("added by three");
});

it("a_late_preview_does_not_show_for_the_fix_before", async () => {
  let late: (value: QuickFixPreview) => void = () => {};
  await pinned(["one", "two"], { answer: (cmd, args) => (cmd === "preview_quick_fix" && args.fix === "one" ? new Promise<QuickFixPreview>((resolve) => (late = resolve)) : undefined) });
  enter(fix(0));
  await rested();
  leave(fix(0));
  enter(fix(1));
  await rested();
  expect(beside()?.textContent).toContain("added by two");
  late(preview("one"));
  await settle(20);
  expect(beside()?.textContent).toContain("added by two");
  expect(beside()?.textContent).not.toContain("added by one");
});

it("a_preview_does_not_open_once_the_pointer_left", async () => {
  let late: (value: QuickFixPreview) => void = () => {};
  await pinned(["one"], { answer: (cmd) => (cmd === "preview_quick_fix" ? new Promise<QuickFixPreview>((resolve) => (late = resolve)) : undefined) });
  enter(fix(0));
  await rested();
  leave(fix(0));
  await settle(CLOSE_DELAY + 25);
  late(preview("one"));
  await settle(20);
  expect(beside()).toBeNull();
});

it("the_preview_follows_its_fix_to_the_next_revision_and_goes_with_it", async () => {
  const found = [problem("d1", ["one", "two"])];
  const { props } = await pinned([], { found });
  enter(fix(1));
  await rested();
  expect(beside()?.textContent).toContain("added by two");
  // The same fix is planned anew with another key.
  found[0] = { ...found[0], fixes: found[0].fixes.map((f) => ({ ...f, key: `${f.key} again` })) };
  props.revision = 5;
  await until(() => beside()?.textContent?.includes("added by two again") === true);
  found[0] = { ...found[0], fixes: found[0].fixes.slice(0, 1) };
  props.revision = 6;
  await until(() => beside() === null);
  expect(main()).not.toBeNull();
});

it("a_fix_that_changes_no_axiom_says_so_beside_the_popup", async () => {
  await pinned(["one"], { answer: (cmd) => (cmd === "preview_quick_fix" ? preview("one", false) : undefined) });
  enter(fix(0));
  await rested();
  expect(beside()?.querySelector(".note")?.textContent?.trim()).toBe("No Axioms Change.");
});

it("the_preview_of_a_fix_shows_what_it_warns_of", async () => {
  await pinned(["one"], { answer: (cmd) => (cmd === "preview_quick_fix" ? { ...preview("one"), warnings: [foreign("isPartOf exists already")] } : undefined) });
  enter(fix(0));
  await rested();
  expect(beside()?.querySelector(".note.warn")?.textContent?.trim()).toBe("isPartOf exists already");
});

it("the_keys_show_the_preview_of_the_fix_they_choose", async () => {
  const { hover, row } = await pinned(["one", "two"]);
  // Pinned by the pointer or by code: nothing until a key or the pointer chooses.
  await rested();
  expect(beside()).toBeNull();
  await press("ArrowDown");
  await until(() => beside()?.textContent?.includes("added by two") === true);
  await press("ArrowUp");
  await until(() => beside()?.textContent?.includes("added by one") === true);
  hover.hide();
  await settle();
  // Asked for with the keyboard: the first fix shows what it does at once.
  row.focus();
  await press("Enter", { altKey: true });
  hover.pin(row, { type: "problem", problems: ["d1"] });
  await until(() => beside()?.textContent?.includes("added by one") === true);
});

it("walking_the_problems_opens_no_preview_by_itself", async () => {
  const { hover, row } = open({ found: [problem("d1", ["one"])] });
  await press("F2");
  hover.pin(row, { type: "problem", problems: ["d1"] }, { n: 1, of: 2 });
  await until(() => main()?.querySelector(".fix") != null);
  await rested();
  expect(beside()).toBeNull();
});

it("escape_closes_the_menu_then_the_preview_then_the_popup", async () => {
  const { row } = await pinned(["one", "two"]);
  const box = inPopup(".pa");
  expect(document.activeElement).toBe(box);
  const pencil = inPopup(".pencil");
  pencil.focus();
  pencil.dispatchEvent(new MouseEvent("click", { bubbles: true }));
  await settle();
  expect(document.querySelector('[role="menu"]')).not.toBeNull();
  await press("Escape");
  expect(document.querySelector('[role="menu"]')).toBeNull();
  expect(document.activeElement).toBe(pencil);
  box.focus();
  await press("ArrowDown");
  await until(() => beside() !== null);
  await press("Escape");
  expect(beside()).toBeNull();
  expect(main()).not.toBeNull();
  expect(document.activeElement).toBe(box);
  await press("Escape");
  expect(main()).toBeNull();
  expect(document.activeElement).toBe(row);
});

it("escape_closes_a_popup_whose_preview_does_not_show", async () => {
  for (const answered of [() => new Promise(() => {}), () => Promise.reject(new Error("gone"))]) {
    const { hover } = await pinned(["one", "two"], { answer: (cmd) => (cmd === "preview_quick_fix" ? answered() : undefined) });
    await press("ArrowDown");
    expect(beside()).toBeNull();
    await press("Escape");
    expect(main()).toBeNull();
    expect(hover.target).toBeNull();
    await cleanUp({ afterUnmount: () => ws?.stop() });
  }
});

it("the_chosen_fix_and_its_preview_are_told", async () => {
  await pinned(["one", "two", "three"]);
  const box = inPopup(".pa");
  const told = () => document.getElementById(box.getAttribute("aria-activedescendant") ?? "");
  expect(told()).toBe(fix(0));
  await press("ArrowDown");
  expect(told()).toBe(inPopup(".mf"));
  expect(beside()).toBeNull();
  await press("Enter");
  await until(() => beside() !== null);
  expect(told()).toBe(fix(1));
  const chosen = fix(1);
  expect(document.getElementById(chosen.getAttribute("aria-describedby") ?? "")).toBe(beside());
  await press("ArrowDown");
  expect(told()).toBe(fix(2));
  expect(chosen.hasAttribute("aria-describedby")).toBe(false);
});

it("the_first_fix_shows_what_it_does_when_the_fixes_of_the_pinned_problem_are_asked_for", async () => {
  // Also where the settings hide the fixes until then.
  for (const problemFixes of [true, false]) {
    uiSettings.current = uiSettingsOf({ hoverOpenMs: OPEN_DELAY, hoverCloseMs: CLOSE_DELAY, problemFixes });
    const { hover, row } = open({ found: [problem("d1", ["one", "two"])] });
    await press("F2");
    hover.pin(row, { type: "problem", problems: ["d1"] }, { n: 1, of: 2 });
    await until(() => main()?.querySelector(".pa") != null);
    await settle();
    expect(beside()).toBeNull();
    // Asked for elsewhere, in the menu: the problem is pinned once more.
    await press("Alt", { altKey: true });
    hover.pin(row, { type: "problem", problems: ["d1"] });
    await until(() => beside()?.textContent?.includes("added by one") === true);
    hover.hide();
    await cleanUp({ afterUnmount: () => ws?.stop() });
  }
});

it("alt_enter_in_a_pinned_problem_shows_the_fix_and_runs_none", async () => {
  for (const problemFixes of [true, false]) {
    uiSettings.current = uiSettingsOf({ hoverOpenMs: OPEN_DELAY, hoverCloseMs: CLOSE_DELAY, problemFixes });
    const applied: unknown[] = [];
    const answer = (cmd: string, args: Record<string, unknown>) => {
      if (cmd === "apply_quick_fix") applied.push(args.fix);
      return undefined;
    };
    const { hover, row } = open({ found: [problem("d1", ["one", "two"])], answer });
    await press("F2");
    hover.pin(row, { type: "problem", problems: ["d1"] }, { n: 1, of: 2 });
    await until(() => document.activeElement?.matches(".pa") === true);
    expect(beside()).toBeNull();
    // The keys go to the popup alone, which has the focus.
    expect((await press("Enter", { altKey: true })).defaultPrevented).toBe(true);
    await until(() => beside()?.textContent?.includes("added by one") === true);
    // The one chosen meanwhile, also from a button in the popup.
    await press("ArrowDown");
    inPopup(".pencil").focus();
    await press("Enter", { altKey: true });
    await until(() => beside()?.textContent?.includes("added by two") === true);
    expect(document.activeElement).toBe(inPopup(".pa"));
    // No other key with Enter runs one either.
    for (const more of [{ ctrlKey: true }, { shiftKey: true }, { metaKey: true }, { altKey: true, ctrlKey: true }]) {
      expect((await press("Enter", more)).defaultPrevented).toBe(false);
    }
    await settle(20);
    expect(main()).not.toBeNull();
    expect(applied).toEqual([]);
    await press("Enter");
    await until(() => applied.length > 0);
    expect(applied).toEqual(["two"]);
    expect(hover.target).toBeNull();
    await cleanUp({ afterUnmount: () => ws?.stop() });
  }
});

it("enter_with_alt_or_shift_is_no_click_on_a_reference", async () => {
  const { hover, row } = open();
  hover.pin(row, { type: "entity", iri: "urn:a" });
  await until(() => main()?.querySelector('[data-ref="urn:b"]') != null);
  await settle();
  inPopup('[data-ref="urn:b"]').focus();
  for (const more of [{ altKey: true }, { shiftKey: true }]) {
    expect((await press("Enter", more)).defaultPrevented).toBe(false);
    expect(hover.history).toEqual([]);
  }
});

it("what_comes_under_a_resting_pointer_opens_no_preview", async () => {
  // WebKit sends a move for it, at the place the pointer rests.
  await pinned(["one", "two"]);
  enter(fix(0));
  await rested();
  expect(beside()?.textContent).toContain("added by one");
  leave(fix(0));
  await press("ArrowDown");
  await until(() => beside()?.textContent?.includes("added by two") === true);
  enter(fix(0), true);
  await rested();
  expect(main()!.querySelector(".sel")).toBe(fix(1));
  expect(beside()?.textContent).toContain("added by two");
  const reference = inPopup('.pa [data-ref="urn:b"]');
  enter(reference, true);
  await rested();
  expect(beside()?.textContent).toContain("added by two");
  enter(reference);
  await rested();
  expect(beside()?.textContent).toContain("Name of urn:b");
});

it("escape_closes_a_popup_under_the_pointer_and_keeps_its_meaning", async () => {
  await hovered();
  enter(inPopup('[data-ref="urn:b"]'));
  await rested();
  const escape = await press("Escape");
  expect(main()).toBeNull();
  expect(beside()).toBeNull();
  expect(escape.defaultPrevented).toBe(false);
});

it("the_preview_ends_with_its_popup", async () => {
  const { hover, row } = await pinned(["one"]);
  enter(fix(0));
  await rested();
  expect(beside()).not.toBeNull();
  // The view of the row went, as when its project closes.
  row.remove();
  await settle();
  expect(main()).toBeNull();
  expect(beside()).toBeNull();
  expect(hover.pinned).toBe(false);
});

it("pressing_the_popup_origin_again_keeps_the_same_popup_open", async () => {
  const { hover, row } = open({ found: [problem("d1", ["one"])] });
  const origin = document.createElement("span");
  const icon = document.createElement("span");
  origin.append(icon);
  document.body.append(origin);
  origin.getBoundingClientRect = () => new DOMRect(36, 90, 16, 16);
  const pin = () => hover.pinElement(row, ["d1"], null, origin);
  origin.addEventListener("pointerdown", pin);
  origin.addEventListener("click", pin);
  pin();
  await until(() => main()?.querySelector(".pa") != null);
  expect(hover.rect?.left).toBe(36);
  const popup = main();
  icon.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
  await settle();
  icon.click();
  await settle();
  expect(main()).toBe(popup);
  expect(hover.pinnings).toBe(1);
  row.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
  await settle();
  expect(main()).toBeNull();
});

it("a_press_in_the_preview_keeps_the_pinned_popup", async () => {
  await pinned(["one"]);
  enter(fix(0));
  await rested();
  beside()!.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
  await settle();
  expect(main()).not.toBeNull();
  // Any other popup is outside.
  const other = document.createElement("div");
  other.dataset.popup = "";
  document.body.append(other);
  other.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
  await settle();
  expect(main()).toBeNull();
});

it("the_references_of_a_pinned_popup_are_used_with_the_keys", async () => {
  const { hover, row } = open();
  hover.pin(row, { type: "entity", iri: "urn:a" });
  await until(() => main()?.querySelector('[data-ref="urn:b"]') != null);
  await settle();
  const link = inPopup('[data-ref="urn:b"]');
  expect(link.tabIndex).toBe(0);
  expect(inPopup(".pop-name").tabIndex).toBe(-1);
  // As Tab does.
  await press("Tab");
  link.focus();
  await until(() => beside()?.textContent?.includes("Name of urn:b") === true);
  await press("Enter");
  await until(() => main()?.textContent?.includes("Name of urn:b") === true);
  // The focus stays in the popup, so that Escape still closes it.
  expect(main()!.contains(document.activeElement)).toBe(true);
  await press("Escape");
  expect(main()).toBeNull();
  expect(document.activeElement).toBe(row);
});

it("space_presses_a_reference_as_enter_does", async () => {
  const { hover, row } = open();
  hover.pin(row, { type: "entity", iri: "urn:a" });
  await until(() => main()?.querySelector('[data-ref="urn:b"]') != null);
  await settle();
  const link = inPopup('[data-ref="urn:b"]');
  expect(link.getAttribute("role")).toBe("button");
  link.focus();
  const space = await press(" ");
  // It does not scroll as well.
  expect(space.defaultPrevented).toBe(true);
  await until(() => main()?.textContent?.includes("Name of urn:b") === true);
});

it("a_menu_in_a_popup_under_the_pointer_gives_the_focus_back_with_it", async () => {
  const { hover, row } = open({ found: [problem("d1", ["one"])] });
  hover.showAt(row, { type: "problem", problems: ["d1"] });
  await until(() => main()?.querySelector(".pencil") != null);
  hover.enterPopup();
  const pencil = inPopup(".pencil");
  pencil.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
  pencil.focus();
  hover.leavePopup();
  await settle(CLOSE_DELAY + 25);
  expect(main()).toBeNull();
  expect(document.activeElement).toBe(row);
});
