// Where a context popup and its preview stand in a real layout: content that comes later or in place of other content is
// measured again; the popup stays in the window, beside its element and under the pointer in it.

import { afterEach, expect, onTestFinished, test } from "vitest";
import { page, userEvent } from "vitest/browser";
import type { Diagnostic, ReferenceView } from "../api/bindings";
import { reactive } from "../../test/state.svelte";
import { foreign, msg } from "../i18n/i18n.svelte";
import { coreMock, LOOKS, mockApp, mounted, projectInfo, settled, until } from "../scene";
import { Workspace } from "../shell/workspace.svelte";
import { clearAnswers } from "./answers";
import ContextPopup from "./ContextPopup.svelte";
import { Hover } from "./hover.svelte";

afterEach(() => page.viewport(1280, 800));

/** The popup of `iri` with this many axioms; that of A names B in each, any other nothing. */
const view = (iri: string, axioms: number): ReferenceView => ({
  revision: 4,
  partial: false,
  iri,
  name: iri,
  shown: { text: iri, source: msg("name-from-fragment"), ambiguous: null },
  kinds: ["Class"],
  declared_in: null,
  editable: true,
  imported_from: null,
  deprecated: false,
  annotations: [],
  axioms: Array.from({ length: axioms }, () => ({ group: foreign("SubClass Of"), tokens: iri === "urn:a" ? [{ type: "Entity" as const, kind: "Class" as const, iri: "urn:b", text: "a class with a name as long as names of classes can be" }] : [] })),
  more_axioms: 0,
  usages: 0,
  namespace: "urn:",
  paths: [],
});
const problem: Diagnostic = {
  id: "d1",
  rule: "r",
  severity: "Warning",
  locations: [],
  message: foreign("Something is wrong"),
  detail: null,
  related: [],
  suppressible: true,
  fixes: [],
};
const NAMES = ["one", "two", ...Array.from({ length: 38 }, (_, i) => `number ${i + 3}`)];
const fixNamed = (key: string): Diagnostic["fixes"][number] => ({ title: foreign(`Fix ${key}`), kind: { type: "Change", components: 1 }, key, name: key });

const box = (selector: string) => document.querySelector(selector)!.getBoundingClientRect();
/** `inner` lies in the window. */
const inWindow = (inner: DOMRect) => {
  expect(inner.left, "left").toBeGreaterThanOrEqual(0);
  expect(inner.top, "top").toBeGreaterThanOrEqual(0);
  expect(inner.right, "right").toBeLessThanOrEqual(window.innerWidth);
  expect(inner.bottom, "bottom").toBeLessThanOrEqual(window.innerHeight);
};
const apart = (a: DOMRect, b: DOMRect) => expect(a.bottom <= b.top || a.top >= b.bottom || a.right <= b.left || a.left >= b.right, "one covers the other").toBe(true);

/** A popup window of this size with an element at `left`, `top`; `axioms` answers how many the popup has at a revision.
 *  Its problem has `fixes` quick fixes, each with a preview of `lines` lines. */
async function stage(
  size: [number, number],
  at: { left: number; top: number },
  axioms: () => number,
  run: (hover: Hover, anchor: HTMLElement, props: { revision: number }) => Promise<void>,
  { fixes = 2, lines = 4 }: { fixes?: number; lines?: number } = {},
) {
  await page.viewport(...size);
  mockApp(LOOKS[0], (cmd, args) => {
    if (cmd === "view_reference") return view(args.iri as string, args.iri === "urn:a" ? axioms() : 0);
    if (cmd === "diagnostics_by_id") return [{ ...problem, fixes: NAMES.slice(0, fixes).map(fixNamed) }];
    if (cmd === "preview_quick_fix") return { key: "p", files: [], label: foreign("Fix"), added: Array.from({ length: lines }, () => ({ tokens: [{ type: "Keyword", text: "added" }], depth: 0 })), removed: [], other: [], warnings: [], confirm: false };
    return coreMock(cmd, args);
  });
  const ws = new Workspace();
  ws.project = projectInfo();
  const hover = new Hover(() => undefined);
  const detach = hover.attach(document);
  onTestFinished(() => {
    detach();
    clearAnswers();
    ws.stop();
  });
  const props = reactive({ hover, ws, revision: 4, tagClass: () => "o-1" });
  await mounted(ContextPopup, props, async () => {
    const anchor = document.createElement("span");
    anchor.id = "anchor";
    anchor.textContent = "Element";
    anchor.style.cssText = `position:absolute;left:${at.left}px;top:${at.top}px`;
    document.body.append(anchor);
    await run(hover, anchor, props);
  });
}

test("late_content_is_measured_again_and_stays_in_the_window", async () => {
  let count = 1;
  await stage([900, 600], { left: 830, top: 40 }, () => count, async (hover, anchor, props) => {
    hover.showAt(anchor, { type: "entity", iri: "urn:a" });
    await until(() => document.querySelector(".gpop .pop-iri") !== null, "the popup");
    await settled();
    const small = box(".gpop");
    inWindow(small);
    apart(small, box("#anchor"));
    // More comes: it grows on the same side as far as it may, then scrolls.
    count = 40;
    props.revision = 5;
    await until(() => document.querySelectorAll(".gpop .grp").length === 40, "the long content");
    await settled();
    const big = box(".gpop");
    expect(big.height).toBeGreaterThan(small.height);
    expect(big.height).toBeLessThanOrEqual(420);
    inWindow(big);
    apart(big, box("#anchor"));
    const scroller = document.querySelector<HTMLElement>(".gpop-s")!;
    expect(scroller.scrollHeight).toBeGreaterThan(scroller.clientHeight);
    scroller.scrollTop = 200;
    window.dispatchEvent(new Event("resize"));
    await settled();
    expect(scroller.scrollTop, "where the user scrolled to").toBe(200);
  });
});

test("a_swapped_popup_takes_the_size_of_its_content_under_the_pointer", async () => {
  await stage([900, 600], { left: 100, top: 40 }, () => 12, async (hover, anchor) => {
    hover.showAt(anchor, { type: "entity", iri: "urn:a" });
    await until(() => document.querySelectorAll(".gpop .grp").length === 12, "the popup");
    await settled();
    const before = box(".gpop");
    const links = document.querySelectorAll<HTMLElement>('.gpop [data-ref="urn:b"]');
    const last = links[links.length - 1];
    const at = last.getBoundingClientRect();
    await userEvent.click(last, { position: { x: at.width - 4, y: at.height / 2 } });
    await until(() => document.querySelector(".gpop .back") !== null && document.querySelectorAll(".gpop .grp").length === 0, "the content of the other");
    await settled();
    const after = box(".gpop");
    expect(after.height).toBeLessThan(before.height);
    const [x, y] = [at.right - 4, at.top + at.height / 2];
    expect(document.elementFromPoint(x, y)?.closest(".gpop"), "the popup under the pointer").not.toBeNull();
    inWindow(after);
    apart(after, box("#anchor"));
  });
});

test("the_preview_in_a_small_window_leaves_its_row_and_the_pointer_free", async () => {
  await stage([640, 420], { left: 200, top: 60 }, () => 0, async (hover, anchor) => {
    hover.pin(anchor, { type: "problem", problems: ["d1"] });
    await until(() => document.querySelectorAll(".gpop .fix").length === 2, "the fixes");
    for (const row of document.querySelectorAll<HTMLElement>(".gpop .fix")) {
      await userEvent.hover(row);
      // That of the row before may still show.
      await until(() => document.querySelector(".spop") !== null && hover.beside.row === row, "the preview");
      await settled();
      inWindow(box(".spop"));
      apart(box(".spop"), row.getBoundingClientRect());
      const { left, top } = box(".spop");
      expect(document.elementFromPoint(left + 5, top + 5)?.closest(".spop") ?? null, "the pointer goes through it").toBeNull();
    }
  });
});

test("the_preview_in_a_wide_window_stands_beside_the_popup", async () => {
  await stage([1280, 800], { left: 100, top: 60 }, () => 0, async (hover, anchor) => {
    hover.pin(anchor, { type: "problem", problems: ["d1"] });
    await until(() => document.querySelectorAll(".gpop .fix").length === 2, "the fixes");
    await userEvent.hover(document.querySelectorAll(".gpop .fix")[1]);
    await until(() => document.querySelector(".spop") !== null, "the preview");
    await settled();
    inWindow(box(".spop"));
    apart(box(".spop"), box(".gpop"));
  });
});

const rows = () => [...document.querySelectorAll<HTMLElement>(".gpop .fix")];
/** The pinned popup of a problem whose many fixes all show. */
async function unfolded(hover: Hover, anchor: HTMLElement) {
  hover.pin(anchor, { type: "problem", problems: ["d1"] });
  await until(() => document.querySelector(".gpop .mf") !== null, "the fixes");
  document.querySelector<HTMLElement>(".gpop .mf")!.click();
  await until(() => rows().length === NAMES.length, "all fixes");
  await settled();
}
/** Long enough for the browser to tell a page that other content came under a resting pointer. */
const rest = () => new Promise((resolve) => setTimeout(resolve, 200));

test("rows_that_scroll_under_a_resting_pointer_are_not_chosen", async () => {
  await stage(
    [1280, 800],
    { left: 100, top: 60 },
    () => 0,
    async (hover, anchor) => {
      await unfolded(hover, anchor);
      const scroller = document.querySelector<HTMLElement>(".gpop-s")!;
      const sight = () => rows().filter((row) => row.getBoundingClientRect().bottom <= scroller.getBoundingClientRect().bottom);
      const from = sight().length - 1;
      const { left, top } = sight()[from].getBoundingClientRect();
      const under = () => rows().indexOf(document.elementFromPoint(left + 20, top + 12)!.closest(".fix")!);
      await userEvent.hover(sight()[from], { position: { x: 20, y: 12 } });
      await until(() => rows()[from].classList.contains("sel"), "the row under the pointer");
      document.querySelector<HTMLElement>(".gpop .pa")!.focus();
      for (let row = from + 1; row < from + 5; row++) {
        await userEvent.keyboard("{ArrowDown}");
        await rest();
        expect(rows().findIndex((r) => r.classList.contains("sel")), "the chosen row").toBe(row);
      }
      expect(scroller.scrollTop).toBeGreaterThan(0);
      expect(under(), "the pointer rests on another row").not.toBe(from);
      // The delays of the pointer are over: the preview is still that of the row the keys chose.
      await new Promise((resolve) => setTimeout(resolve, 600));
      expect(rows().indexOf(hover.beside.row!)).toBe(from + 4);
      expect(document.querySelector(".spop")).not.toBeNull();
      // Moved again, the pointer chooses.
      const now = under();
      await userEvent.hover(rows()[now], { position: { x: 24, y: 12 } });
      await until(() => rows()[now].classList.contains("sel"), "the row the pointer moved on");
    },
    { fixes: NAMES.length },
  );
});

test("a_long_preview_scrolls_with_the_keys", async () => {
  for (const size of [[1280, 800], [640, 420]] as const) {
    await stage(
      [...size],
      { left: 100, top: 60 },
      () => 0,
      async (hover, anchor) => {
        hover.pin(anchor, { type: "problem", problems: ["d1"] });
        await until(() => rows().length === 2, "the fixes");
        await settled();
        await userEvent.keyboard("{ArrowDown}");
        await until(() => document.querySelector(".spop-s .change") !== null, "the preview");
        await settled();
        const preview = document.querySelector<HTMLElement>(".spop-s")!;
        expect(preview.scrollHeight).toBeGreaterThan(preview.clientHeight);
        await userEvent.keyboard("{PageDown}");
        await rest();
        const down = preview.scrollTop;
        expect(down).toBeGreaterThan(0);
        expect(down).toBeLessThan(preview.clientHeight);
        expect(document.querySelector<HTMLElement>(".gpop-s")!.scrollTop).toBe(0);
        await userEvent.keyboard("{PageUp}");
        await rest();
        expect(preview.scrollTop).toBe(0);
        expect(rows()[1].classList.contains("sel"), "the choice stays").toBe(true);
      },
      { lines: 120 },
    );
  }
});

test("the_preview_stays_at_its_row_while_the_popup_scrolls", async () => {
  await stage(
    [1280, 800],
    { left: 100, top: 60 },
    () => 0,
    async (hover, anchor) => {
      await unfolded(hover, anchor);
      const scroller = document.querySelector<HTMLElement>(".gpop-s")!;
      document.querySelector<HTMLElement>(".gpop .pa")!.focus();
      for (let i = 0; i < 4; i++) await userEvent.keyboard("{ArrowDown}");
      await until(() => document.querySelector(".spop") !== null, "the preview");
      await settled();
      const row = hover.beside.row!;
      const before = box(".spop").top;
      expect(Math.abs(before - row.getBoundingClientRect().top)).toBeLessThan(2);
      scroller.scrollTop += 48;
      await rest();
      expect(box(".spop").top).toBeLessThan(before - 40);
      expect(Math.abs(box(".spop").top - row.getBoundingClientRect().top)).toBeLessThan(2);
      // Out of sight, it stays at the edge of the popup.
      scroller.scrollTop = scroller.scrollHeight;
      await rest();
      expect(row.getBoundingClientRect().bottom).toBeLessThan(box(".gpop").top);
      expect(Math.abs(box(".spop").top - box(".gpop").top)).toBeLessThan(2);
    },
    { fixes: NAMES.length },
  );
});

test("a_preview_stays_scrolled_while_its_place_is_measured_again", async () => {
  await stage(
    [1280, 800],
    { left: 100, top: 60 },
    () => 0,
    async (hover, anchor) => {
      await unfolded(hover, anchor);
      document.querySelector<HTMLElement>(".gpop .pa")!.focus();
      for (let i = 0; i < 4; i++) await userEvent.keyboard("{ArrowDown}");
      await until(() => document.querySelector(".spop-s .change") !== null, "the preview");
      await settled();
      const preview = document.querySelector<HTMLElement>(".spop-s")!;
      await userEvent.keyboard("{PageDown}");
      await rest();
      const down = preview.scrollTop;
      expect(down).toBeGreaterThan(0);
      document.querySelector<HTMLElement>(".gpop-s")!.scrollTop += 24;
      await rest();
      expect(preview.scrollTop, "where the user scrolled to").toBe(down);
      // That of another fix begins at its top.
      await userEvent.keyboard("{ArrowDown}");
      await rest();
      await settled();
      expect(document.querySelector<HTMLElement>(".spop-s")!.scrollTop).toBe(0);
    },
    { fixes: NAMES.length, lines: 120 },
  );
});
