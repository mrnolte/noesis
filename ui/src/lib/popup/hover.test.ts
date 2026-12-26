import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { Hover, type HoverTarget } from "./hover.svelte";
import { uiSettings } from "../settings.svelte";
import { uiSettingsOf } from "../../test/helpers";

/** The user's settings of these tests, with times of their own. */
const OPEN_DELAY = 300;
const CLOSE_DELAY = 150;
beforeEach(() => {
  uiSettings.current = uiSettingsOf({ hoverOpenMs: OPEN_DELAY, hoverCloseMs: CLOSE_DELAY });
});

let detach: (() => void) | null = null;

beforeEach(() => {
  vi.useFakeTimers();
  document.body.innerHTML = `
    <p><span id="machine" class="ref" data-ref="https://w3id.org/acme/mfg#Machine">Machine</span> and
    <span id="doc" class="ont ref" data-doc="3">mfg</span> and <span id="plain">text</span></p>
    <div id="popup"><span id="inner" class="ref" data-ref="https://w3id.org/acme/mfg#Asset">Asset</span></div>`;
});

afterEach(() => {
  detach?.();
  detach = null;
  vi.useRealTimers();
  document.body.innerHTML = "";
  document.body.className = "";
});

function over(id: string) {
  document.getElementById(id)?.dispatchEvent(new MouseEvent("pointerover", { bubbles: true }));
}
function out(id: string, to?: string) {
  document
    .getElementById(id)
    ?.dispatchEvent(new MouseEvent("pointerout", { bubbles: true, relatedTarget: to ? document.getElementById(to) : null }));
}

describe("the focus of a pinned popup", () => {
  const byId = (id: string) => document.getElementById(id)!;
  const problem: HoverTarget = { type: "problem", problems: ["d1"] };
  /** A list with two rows; the popup of the first row's problem is pinned and has the focus. */
  function pinned() {
    document.body.innerHTML = `
      <div id="list" tabindex="0"><p id="one" tabindex="-1"><b id="mark" data-problems="d1">x</b></p><p id="two" tabindex="-1"><b id="mark2" data-problems="d2">y</b></p></div>
      <div data-popup><button id="in">Close</button></div><button id="other">Other</button>`;
    const hover = new Hover(() => undefined);
    detach = hover.attach(document);
    byId("one").focus();
    hover.pin(byId("mark"), problem);
    byId("in").focus();
    return hover;
  }

  it("goes_back_to_what_had_it_when_the_popup_closes", () => {
    pinned().hide();
    expect(document.activeElement).toBe(byId("one"));
  });

  it("goes_back_from_the_next_problem_to_its_row", () => {
    const hover = pinned();
    byId("two").focus();
    hover.pin(byId("mark2"), problem);
    byId("in").focus();
    // Pinned once more from the popup itself.
    hover.pin(byId("mark2"), problem);
    hover.hide();
    expect(document.activeElement).toBe(byId("two"));
  });

  it("stays_where_the_user_went_meanwhile", () => {
    const hover = pinned();
    byId("other").focus();
    hover.hide();
    expect(document.activeElement).toBe(byId("other"));
  });

  it("goes_to_the_list_when_the_row_is_gone", () => {
    const hover = pinned();
    byId("one").remove();
    hover.hide();
    expect(document.activeElement).toBe(byId("list"));
  });

  it("is_left_alone_by_a_popup_that_was_not_pinned", () => {
    const hover = pinned();
    hover.showAt(byId("mark"), problem);
    (document.activeElement as HTMLElement).blur();
    hover.hide();
    expect(document.activeElement).toBe(document.body);
  });
});

describe("context popup", () => {
  it("without_the_settings_no_popup_opens", () => {
    uiSettings.current = null;
    const hover = new Hover(() => undefined);
    detach = hover.attach(document);
    over("machine");
    vi.advanceTimersByTime(10_000);
    expect(hover.target).toBeNull();
  });

  it("popup_opens_and_closes_after_the_times_of_the_settings", () => {
    const hover = new Hover(() => undefined);
    detach = hover.attach(document);
    over("machine");
    vi.advanceTimersByTime(OPEN_DELAY - 1);
    expect(hover.target).toBeNull();
    vi.advanceTimersByTime(1);
    expect(hover.target).toEqual({ type: "entity", iri: "https://w3id.org/acme/mfg#Machine" });
    out("machine");
    vi.advanceTimersByTime(CLOSE_DELAY - 1);
    expect(hover.target).not.toBeNull();
    vi.advanceTimersByTime(1);
    expect(hover.target).toBeNull();
    // The pointer in the popup keeps it open.
    over("machine");
    vi.advanceTimersByTime(OPEN_DELAY);
    out("machine");
    hover.enterPopup();
    vi.advanceTimersByTime(CLOSE_DELAY * 3);
    expect(hover.target).not.toBeNull();
    hover.leavePopup();
    vi.advanceTimersByTime(CLOSE_DELAY);
    expect(hover.target).toBeNull();
    // A document is a reference too.
    over("doc");
    vi.advanceTimersByTime(OPEN_DELAY);
    expect(hover.target).toEqual({ type: "doc", doc: 3 });
  });

  it("ctrl_click_opens_tab", () => {
    const opened: HoverTarget[] = [];
    const hover = new Hover((target) => opened.push(target));
    detach = hover.attach(document);
    let plain = 0;
    document.getElementById("machine")?.addEventListener("click", () => plain++);
    document.getElementById("machine")?.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true }));
    expect(opened).toEqual([]);
    expect(plain).toBe(1);
    document.getElementById("machine")?.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true, ctrlKey: true }));
    document.getElementById("doc")?.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true, metaKey: true }));
    document.getElementById("inner")?.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true, ctrlKey: true }));
    expect(opened).toEqual([
      { type: "entity", iri: "https://w3id.org/acme/mfg#Machine" },
      { type: "doc", doc: 3 },
      { type: "entity", iri: "https://w3id.org/acme/mfg#Asset" },
    ]);
    expect(plain).toBe(1);
  });

  it("ctrl_click_on_a_link_opens_the_browser", () => {
    const opened: HoverTarget[] = [];
    const links: string[] = [];
    const hover = new Hover(
      (target) => opened.push(target),
      (href) => links.push(href),
    );
    detach = hover.attach(document);
    const link = document.createElement("span");
    link.className = "md-a ref";
    link.dataset.href = "https://example.org/doc";
    document.body.append(link);
    link.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true }));
    expect(links).toEqual([]);
    link.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true, ctrlKey: true }));
    expect(links).toEqual(["https://example.org/doc"]);
    expect(opened).toEqual([]);
    link.remove();
  });

  it("ctrl_underlines_references", () => {
    const hover = new Hover(() => undefined);
    detach = hover.attach(document);
    // Pressing the key alone, without moving the mouse, marks the window (CSS underlines refs under the pointer).
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "Control", ctrlKey: true }));
    expect(document.body.classList.contains("ctrl")).toBe(true);
    expect(hover.ctrl).toBe(true);
    document.dispatchEvent(new KeyboardEvent("keyup", { key: "Control", ctrlKey: false }));
    expect(document.body.classList.contains("ctrl")).toBe(false);
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "Meta", metaKey: true }));
    expect(document.body.classList.contains("ctrl")).toBe(true);
    window.dispatchEvent(new Event("blur"));
    expect(document.body.classList.contains("ctrl")).toBe(false);
  });
});

describe("links with popups", () => {
  it("link_with_popup", async () => {
    document.body.innerHTML = `<span id="known" class="md-a ref" data-href="https://w3id.org/acme/mfg#Asset" title="https://w3id.org/acme/mfg#Asset">Asset</span>
      <span id="web" class="md-a ref" data-href="https://example.org" title="https://example.org">web</span>
      <span id="file" class="ref" data-file="C:/p/catalog-v001.xml">catalog</span>`;
    const asked: string[] = [];
    const files: string[] = [];
    const hover = new Hover(
      () => undefined,
      () => undefined,
      (path) => files.push(path),
      async (href) => {
        asked.push(href);
        return href.includes("acme") ? { type: "entity", iri: href } : null;
      },
    );
    detach = hover.attach(document);
    // A link into the project: its popup instead of the tooltip with the address.
    over("known");
    await vi.advanceTimersByTimeAsync(OPEN_DELAY);
    expect(hover.target).toEqual({ type: "entity", iri: "https://w3id.org/acme/mfg#Asset" });
    expect(document.getElementById("known")?.hasAttribute("title")).toBe(false);
    out("known");
    await vi.advanceTimersByTimeAsync(CLOSE_DELAY);
    expect(hover.target).toBeNull();
    // A web link keeps its tooltip and has no popup.
    over("web");
    await vi.advanceTimersByTimeAsync(OPEN_DELAY);
    expect(hover.target).toBeNull();
    expect(document.getElementById("web")?.getAttribute("title")).toBe("https://example.org");
    expect(asked).toEqual(["https://w3id.org/acme/mfg#Asset", "https://example.org"]);
    // A file opens with Ctrl+click.
    document.getElementById("file")?.dispatchEvent(new MouseEvent("click", { bubbles: true, ctrlKey: true }));
    expect(files).toEqual(["C:/p/catalog-v001.xml"]);
  });
});

describe("references in a popup", () => {
  function inPopup() {
    document.getElementById("popup")?.setAttribute("data-popup", "");
  }

  it("no_popup_from_popup", () => {
    inPopup();
    const hover = new Hover(() => undefined);
    detach = hover.attach(document);
    over("machine");
    vi.advanceTimersByTime(OPEN_DELAY);
    hover.enterPopup();
    over("inner");
    vi.advanceTimersByTime(OPEN_DELAY * 2);
    expect(hover.target).toEqual({ type: "entity", iri: "https://w3id.org/acme/mfg#Machine" });
  });

  it("click_swaps_content_and_back", () => {
    inPopup();
    const opened: HoverTarget[] = [];
    const hover = new Hover((target) => opened.push(target));
    detach = hover.attach(document);
    over("machine");
    vi.advanceTimersByTime(OPEN_DELAY);
    hover.enterPopup();
    const popup = document.getElementById("popup") as HTMLElement;
    popup.getBoundingClientRect = () => new DOMRect(40, 100, 380, 200);
    document.getElementById("inner")?.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true }));
    expect(hover.target).toEqual({ type: "entity", iri: "https://w3id.org/acme/mfg#Asset" });
    expect(hover.history).toEqual([{ type: "entity", iri: "https://w3id.org/acme/mfg#Machine" }]);
    expect(hover.swapped).toMatchObject({ left: 40, top: 100, width: 380, height: 200 });
    expect(opened).toEqual([]);
    hover.back();
    expect(hover.target).toEqual({ type: "entity", iri: "https://w3id.org/acme/mfg#Machine" });
    expect(hover.history).toEqual([]);
    // A plain click outside a popup swaps nothing.
    document.getElementById("doc")?.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true }));
    expect(hover.target).toEqual({ type: "entity", iri: "https://w3id.org/acme/mfg#Machine" });
    // A new popup from outside starts without history.
    hover.leavePopup();
    vi.advanceTimersByTime(CLOSE_DELAY);
    expect(hover.target).toBeNull();
    expect(hover.swapped).toBeNull();
  });

  it("ctrl_click_in_popup_opens", () => {
    inPopup();
    const opened: HoverTarget[] = [];
    const hover = new Hover((target) => opened.push(target));
    detach = hover.attach(document);
    over("machine");
    vi.advanceTimersByTime(OPEN_DELAY);
    document.getElementById("inner")?.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true, ctrlKey: true }));
    expect(opened).toEqual([{ type: "entity", iri: "https://w3id.org/acme/mfg#Asset" }]);
    expect(hover.target).toBeNull();
  });
});

describe("popups end with their element", () => {
  it("pinned_popup_closes_when_its_element_is_hidden_or_removed", async () => {
    const hover = new Hover(() => undefined);
    detach = hover.attach(document);
    const machine = document.getElementById("machine") as HTMLElement;
    const pane = machine.parentElement as HTMLElement;
    hover.pinElement(machine, ["p1"]);
    expect(hover.target).not.toBeNull();
    // Its tab goes to the back: nothing reaches the popup but the element hidden with it.
    pane.hidden = true;
    await Promise.resolve();
    expect(hover.target).toBeNull();
    expect(hover.pinned).toBe(false);
    pane.hidden = false;
    hover.showAt(machine, { type: "entity", iri: "https://w3id.org/acme/mfg#Machine" });
    machine.remove();
    await Promise.resolve();
    expect(hover.target).toBeNull();
  });

  it("popup_stays_while_its_element_is_shown", async () => {
    const hover = new Hover(() => undefined);
    detach = hover.attach(document);
    const machine = document.getElementById("machine") as HTMLElement;
    hover.pinElement(machine, ["p1"]);
    // Changes elsewhere leave it.
    (document.getElementById("plain") as HTMLElement).hidden = true;
    document.body.append(document.createElement("div"));
    await Promise.resolve();
    expect(hover.target).toEqual({ type: "problem", problems: ["p1"] });
  });

  it("popup_belongs_to_the_element_it_was_last_shown_at", async () => {
    const hover = new Hover(() => undefined);
    detach = hover.attach(document);
    const machine = document.getElementById("machine") as HTMLElement;
    const twin = document.createElement("span");
    twin.dataset.ref = machine.dataset.ref;
    const aside = document.createElement("div");
    aside.append(twin);
    document.body.append(aside);
    const target: HoverTarget = { type: "entity", iri: "https://w3id.org/acme/mfg#Machine" };
    hover.showAt(machine, target);
    hover.showAt(twin, target);
    // The first element going leaves it; the one it stands at now ends it.
    (machine.parentElement as HTMLElement).hidden = true;
    await Promise.resolve();
    expect(hover.target).toEqual(target);
    aside.hidden = true;
    await Promise.resolve();
    expect(hover.target).toBeNull();
  });

  it("popup_closes_when_the_browser_no_longer_renders_its_element", async () => {
    const hover = new Hover(() => undefined);
    detach = hover.attach(document);
    const machine = document.getElementById("machine") as HTMLElement;
    let rendered = true;
    machine.checkVisibility = () => rendered;
    hover.pinElement(machine, ["p1"]);
    // Hidden by a style of a section above it, not by `hidden`.
    rendered = false;
    (machine.parentElement as HTMLElement).className = "collapsed";
    await Promise.resolve();
    expect(hover.target).toBeNull();
  });
});
