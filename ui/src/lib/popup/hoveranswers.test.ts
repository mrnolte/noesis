// The hover opens what the pointer rests on, keeps a pinned popup, ends with its document, and the answers behind
// the popups are asked once per target and revision without keeping failures or answers of an invalidated round.

import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { flushSync, tick } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ReferenceView } from "../api/bindings";
import { Workspace } from "../shell/workspace.svelte";
import { answerFor, cachedAnswer, clearAnswers, invalidateAnswers } from "./answers";
import ContextPopup from "./ContextPopup.svelte";
import { Hover, type HoverTarget } from "./hover.svelte";
import { ProjectSession } from "../shell/session.svelte";
import { followLink, forgetLinks, linkTarget } from "./links";
import { RevisionCache } from "./revisioned";
import SidePopup from "./SidePopup.svelte";
import { cleanUp, emitCore, mountTest, uiSettingsOf } from "../../test/helpers";
import { reactive } from "../../test/state.svelte";
import { uiSettings } from "../settings.svelte";
import { foreign } from "../i18n/i18n.svelte";

/** The user's settings of these tests, with times of their own. */
const OPEN_DELAY = 300;
const CLOSE_DELAY = 150;
beforeEach(() => {
  uiSettings.current = uiSettingsOf({ hoverOpenMs: OPEN_DELAY, hoverCloseMs: CLOSE_DELAY });
});

/** The popup of an entity whose shown name is `name`. */
function reference(iri: string, name: string): ReferenceView {
  return {
    revision: 4,
    partial: false,
    iri,
    name,
    shown: { text: name, source: foreign(""), ambiguous: null },
    kinds: ["Class"],
    declared_in: null,
    editable: false,
    imported_from: null,
    deprecated: false,
    annotations: [],
    axioms: [],
    more_axioms: 0,
    usages: 0,
    namespace: "http://e/",
    paths: [],
  };
}

async function settle() {
  for (let i = 0; i < 5; i++) {
    await new Promise((resolve) => setTimeout(resolve, 5));
    await tick();
  }
  flushSync();
}

let detach: (() => void) | null = null;
afterEach(async () => {
  vi.useRealTimers();
  detach?.();
  detach = null;
  await cleanUp();
  clearAnswers();
  forgetLinks();
  document.body.className = "";
});

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((yes) => (resolve = yes));
  return { promise, resolve };
}

it("a_link_resolved_after_switching_projects_cannot_open_a_tab", async () => {
  const answer = deferred<{ type: "Document"; doc: number }>();
  mockWindows("main");
  mockIPC((cmd) => cmd === "follow_link" ? answer.promise : null, { shouldMockEvents: true });
  const ws = new Workspace();
  const open = vi.spyOn(ws, "openTab").mockImplementation(() => undefined);
  const running = followLink(ws, "urn:x");
  const old = ws.session;
  ws.session = new ProjectSession(ws);
  old.end();
  answer.resolve({ type: "Document", doc: 3 });
  await running;
  expect(open).not.toHaveBeenCalled();
});

function anchor(attrs = 'data-ref="urn:a"') {
  const parent = document.createElement("div");
  parent.innerHTML = `<span ${attrs}>anchor</span>`;
  const element = parent.firstElementChild as HTMLElement;
  document.body.append(element);
  return element;
}

describe("popup answers", () => {
  it("two_popups_waiting_for_the_same_target_ask_once", async () => {
    let calls = 0;
    const answer = deferred<unknown>();
    mockIPC(() => (calls++, answer.promise));
    const target: HoverTarget = { type: "doc", doc: 42 };
    const a = answerFor(target, 4);
    const b = answerFor(target, 4);
    answer.resolve({ revision: 4, title: "x", annotations: [] });
    await Promise.all([a, b]);
    expect(calls).toBe(1);
  });

  it("an_answer_coming_after_invalidation_is_not_kept", async () => {
    const old = deferred<unknown>();
    let calls = 0;
    mockIPC(() => (++calls === 1 ? old.promise : { revision: 4, title: "new", annotations: [] }));
    const target: HoverTarget = { type: "doc", doc: 42 };
    const pending = answerFor(target, 4);
    invalidateAnswers();
    old.resolve({ revision: 4, title: "old", annotations: [] });
    await pending;
    expect(cachedAnswer(target, 4)).toBeNull();
    expect(await answerFor(target, 4)).toMatchObject({ view: { title: "new" } });
  });

  it("answers_are_asked_again_when_the_order_changes", async () => {
    mockWindows("main");
    let calls = 0;
    mockIPC((cmd) => (cmd === "view_reference" ? (calls++, reference("urn:a", "A")) : null), { shouldMockEvents: true });
    const ws = new Workspace();
    ws.listen();
    const target: HoverTarget = { type: "entity", iri: "urn:a" };
    await answerFor(target, 4);
    await emitCore("OrderChanged", { revision: 4 });
    await answerFor(target, 4);
    expect(calls).toBe(2);
    ws.stop();
  });

  it.each(["of the pointer", "beside a list"])("an_open_popup_follows_another_order: %s", async (which) => {
    mockWindows("main");
    let name = "before";
    mockIPC((cmd) => (cmd === "view_reference" ? reference("urn:a", name) : null), { shouldMockEvents: true });
    const ws = new Workspace();
    ws.listen();
    const target: HoverTarget = { type: "entity", iri: "urn:a" };
    if (which === "beside a list") {
      const list = document.createElement("div");
      const row = document.createElement("div");
      list.append(row);
      document.body.append(list);
      mountTest(SidePopup, { target: document.body, props: { target, list, row, revision: 4 } });
    } else {
      const hover = new Hover(() => {});
      detach = hover.attach(document);
      mountTest(ContextPopup, { target: document.body, props: { hover, revision: 4, tagClass: () => "" } });
      hover.showAt(anchor(), target);
    }
    await settle();
    expect(document.body.textContent).toContain("before");
    name = "after";
    await emitCore("OrderChanged", { revision: 4 });
    await settle();
    expect(document.body.textContent).toContain("after");
    ws.stop();
  });

  it("answers_of_older_revisions_are_not_kept", async () => {
    mockIPC((_cmd, args) => ({ revision: 0, title: JSON.stringify(args), annotations: [] }));
    const target: HoverTarget = { type: "doc", doc: 42 };
    await answerFor(target, 4);
    await answerFor(target, 5);
    expect(cachedAnswer(target, 4)).toBeNull();
    expect(cachedAnswer(target, 5)).not.toBeNull();
  });

  it("a_link_that_failed_to_resolve_is_asked_again", async () => {
    const ws = { revision: 7 } as unknown as Workspace;
    let calls = 0;
    mockIPC(() => {
      if (++calls === 1) throw new Error("transient");
      return { type: "Entity", iri: "urn:x" };
    });
    await expect(linkTarget(ws, "urn:x")).rejects.toThrow();
    expect(await linkTarget(ws, "urn:x")).toEqual({ type: "entity", iri: "urn:x" });
    expect(calls).toBe(2);
  });

  it("a_link_that_leads_to_the_web_is_kept_for_its_revision", async () => {
    const ws = { revision: 7 } as unknown as Workspace;
    let calls = 0;
    mockIPC(() => (calls++, { type: "Web", href: "https://example.org/" }));
    expect(await linkTarget(ws, "https://example.org/")).toBeNull();
    expect(await linkTarget(ws, "https://example.org/")).toBeNull();
    expect(calls).toBe(1);
  });
});

describe("hover", () => {
  it("a_quick_leave_and_return_opens_the_popup_after_the_delay", () => {
    vi.useFakeTimers();
    const element = anchor();
    const hover = new Hover(() => {});
    detach = hover.attach(document);
    hover.over(element);
    vi.advanceTimersByTime(100);
    hover.out();
    vi.advanceTimersByTime(100);
    hover.over(element);
    vi.advanceTimersByTime(OPEN_DELAY);
    expect(hover.target).toMatchObject({ type: "entity", iri: "urn:a" });
  });

  it("resting_on_the_waiting_element_does_not_restart_its_delay", () => {
    vi.useFakeTimers();
    const element = anchor();
    const hover = new Hover(() => {});
    detach = hover.attach(document);
    hover.over(element);
    vi.advanceTimersByTime(OPEN_DELAY - 50);
    hover.over(element);
    vi.advanceTimersByTime(50);
    expect(hover.target).toMatchObject({ type: "entity", iri: "urn:a" });
  });

  it("hovering_another_reference_keeps_a_pinned_popup", () => {
    vi.useFakeTimers();
    const a = anchor();
    const b = anchor('data-ref="urn:b"');
    const hover = new Hover(() => {});
    detach = hover.attach(document);
    hover.pin(a, { type: "problem", problems: ["diag"] }, { n: 2, of: 7 });
    hover.over(b);
    vi.advanceTimersByTime(OPEN_DELAY + CLOSE_DELAY);
    expect(hover.target).toMatchObject({ type: "problem", problems: ["diag"] });
    expect(hover.pinned).toBe(true);
    expect(hover.position).toEqual({ n: 2, of: 7 });
    // A new pinning replaces it.
    hover.pin(b, { type: "entity", iri: "urn:b" });
    expect(hover.target).toMatchObject({ type: "entity", iri: "urn:b" });
    expect(hover.position).toBeNull();
  });

  it("a_link_resolved_after_detach_shows_nothing", async () => {
    vi.useFakeTimers();
    const element = anchor('data-href="urn:late"');
    const pending = deferred<HoverTarget | null>();
    const hover = new Hover(() => {}, null, null, () => pending.promise);
    detach = hover.attach(document);
    hover.over(element);
    vi.advanceTimersByTime(OPEN_DELAY);
    detach();
    detach = null;
    pending.resolve({ type: "entity", iri: "urn:late" });
    await Promise.resolve();
    await Promise.resolve();
    expect(hover.target).toBeNull();
  });

  it("a_link_resolved_after_the_pointer_left_shows_nothing", async () => {
    vi.useFakeTimers();
    const element = anchor('data-href="urn:late"');
    const pending = deferred<HoverTarget | null>();
    const hover = new Hover(() => {}, null, null, () => pending.promise);
    detach = hover.attach(document);
    hover.over(element);
    vi.advanceTimersByTime(OPEN_DELAY);
    hover.out();
    pending.resolve({ type: "entity", iri: "urn:late" });
    await Promise.resolve();
    await Promise.resolve();
    expect(hover.target).toBeNull();
  });

  it("detach_takes_the_popup_and_the_ctrl_underline_with_it", () => {
    const element = anchor();
    const hover = new Hover(() => {});
    detach = hover.attach(document);
    hover.showAt(element, { type: "entity", iri: "urn:a" });
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "Control", ctrlKey: true }));
    expect(document.body.classList.contains("ctrl")).toBe(true);
    detach();
    detach = null;
    expect(document.body.classList.contains("ctrl")).toBe(false);
    expect(hover.target).toBeNull();
    expect(hover.ctrl).toBe(false);
  });

  it("a_hover_attached_again_after_detach_works", () => {
    vi.useFakeTimers();
    const element = anchor();
    const hover = new Hover(() => {});
    hover.attach(document)();
    detach = hover.attach(document);
    hover.over(element);
    vi.advanceTimersByTime(OPEN_DELAY);
    expect(hover.target).toMatchObject({ type: "entity", iri: "urn:a" });
  });

  it("back_supersedes_a_pending_link_in_the_same_popup", async () => {
    const pending = deferred<HoverTarget | null>();
    const hover = new Hover(() => {}, null, null, () => pending.promise);
    detach = hover.attach(document);
    const popup = document.createElement("div");
    popup.dataset.popup = "";
    popup.innerHTML = '<span data-href="urn:link">link</span>';
    document.body.append(popup);
    hover.showAt(anchor(), { type: "entity", iri: "urn:a" });
    hover.swap({ type: "entity", iri: "urn:b" });
    popup.querySelector("span")!.click();
    hover.back();
    pending.resolve({ type: "entity", iri: "urn:late" });
    await pending.promise;
    expect(hover.target).toEqual({ type: "entity", iri: "urn:a" });
    expect(hover.history).toEqual([]);
  });

  it("a_hidden_reference_cannot_open_after_the_hover_delay", async () => {
    vi.useFakeTimers();
    const element = anchor();
    const hover = new Hover(() => {});
    detach = hover.attach(document);
    hover.over(element);
    element.hidden = true;
    await vi.advanceTimersByTimeAsync(OPEN_DELAY);
    expect(hover.target).toBeNull();
  });

  it("a_failed_link_lookup_releases_the_previous_popup", async () => {
    vi.useFakeTimers();
    const hover = new Hover(() => {}, null, null, async () => {
      throw new Error("link lookup failed");
    });
    detach = hover.attach(document);
    hover.showAt(anchor(), { type: "entity", iri: "urn:a" });
    hover.out();
    hover.over(anchor('data-href="urn:missing"'));
    await vi.advanceTimersByTimeAsync(OPEN_DELAY + CLOSE_DELAY);
    expect(hover.target).toBeNull();
  });

  it("back_restores_the_original_click_hint", () => {
    const hover = new Hover(() => {});
    detach = hover.attach(document);
    hover.showAt(anchor('data-ref="urn:a" data-click'), { type: "entity", iri: "urn:a" });
    hover.swap({ type: "entity", iri: "urn:b" });
    hover.back();
    expect(hover.click).toBe(true);
  });

  it("the_click_hint_follows_the_anchor_of_the_same_target", () => {
    const hover = new Hover(() => {});
    detach = hover.attach(document);
    hover.showAt(anchor('data-ref="urn:a" data-click'), { type: "entity", iri: "urn:a" });
    expect(hover.click).toBe(true);
    hover.showAt(anchor('data-ref="urn:a"'), { type: "entity", iri: "urn:a" });
    expect(hover.click).toBe(false);
    hover.showAt(anchor('data-ref="urn:a" data-click'), { type: "entity", iri: "urn:a" });
    expect(hover.click).toBe(true);
  });

  it("a_reference_clicked_in_the_popup_supersedes_a_link_clicked_before", async () => {
    const pending = deferred<HoverTarget | null>();
    const hover = new Hover(() => {}, null, null, () => pending.promise);
    detach = hover.attach(document);
    const popup = document.createElement("div");
    popup.dataset.popup = "";
    popup.innerHTML = '<span data-href="urn:link">link</span><span data-ref="urn:c">c</span>';
    document.body.append(popup);
    hover.showAt(anchor(), { type: "entity", iri: "urn:a" });
    popup.querySelectorAll("span")[0].click();
    popup.querySelectorAll("span")[1].click();
    pending.resolve({ type: "entity", iri: "urn:late" });
    await pending.promise;
    await settle();
    expect(hover.target).toEqual({ type: "entity", iri: "urn:c" });
    expect(hover.history).toEqual([{ type: "entity", iri: "urn:a" }]);
  });

  it("a_link_clicked_in_the_popup_and_resolved_after_it_closed_changes_nothing", async () => {
    const element = anchor();
    const pending = deferred<HoverTarget | null>();
    const hover = new Hover(() => {}, null, null, () => pending.promise);
    detach = hover.attach(document);
    hover.showAt(element, { type: "entity", iri: "urn:a" });
    const popup = document.createElement("div");
    popup.dataset.popup = "";
    popup.innerHTML = `<span data-href="urn:link">link</span>`;
    document.body.append(popup);
    popup.querySelector("span")!.dispatchEvent(new MouseEvent("click", { bubbles: true }));
    hover.hide();
    hover.showAt(element, { type: "entity", iri: "urn:a" });
    pending.resolve({ type: "entity", iri: "urn:late" });
    await settle();
    expect(hover.target).toMatchObject({ type: "entity", iri: "urn:a" });
    expect(hover.history).toEqual([]);
  });

  it("a_popup_shown_from_a_menu_replaces_a_pinned_one_and_is_not_pinned", () => {
    const a = anchor();
    const b = anchor('data-ref="urn:b"');
    const hover = new Hover(() => {});
    detach = hover.attach(document);
    hover.pin(a, { type: "problem", problems: ["diag"] }, { n: 1, of: 3 });
    hover.showAt(b, { type: "entity", iri: "urn:b" });
    expect(hover.target).toMatchObject({ type: "entity", iri: "urn:b" });
    expect(hover.pinned).toBe(false);
    expect(hover.position).toBeNull();
  });

  it("moving_within_a_web_link_asks_once_until_it_is_left", async () => {
    vi.useFakeTimers();
    const element = anchor('data-href="https://example.org/"');
    let asked = 0;
    const hover = new Hover(() => {}, null, null, () => (asked++, Promise.resolve(null)));
    detach = hover.attach(document);
    hover.over(element);
    vi.advanceTimersByTime(OPEN_DELAY);
    await vi.runAllTimersAsync();
    hover.over(element);
    vi.advanceTimersByTime(OPEN_DELAY);
    expect(asked).toBe(1);
    hover.out();
    hover.over(element);
    vi.advanceTimersByTime(OPEN_DELAY);
    expect(asked).toBe(2);
  });
});

describe("revision cache edges", () => {
  it("a_request_that_throws_at_once_is_a_rejected_answer", async () => {
    const cache = new RevisionCache<string>();
    const answer = cache.fetch("k", 1, () => {
      throw new Error("at once");
    });
    await expect(answer).rejects.toThrow("at once");
    expect(await cache.fetch("k", 1, () => Promise.resolve("later"))).toBe("later");
  });
});

describe("popups and their answers", () => {
  it("the_context_popup_takes_no_answer_of_a_revision_it_no_longer_shows", async () => {
    const old = deferred<ReferenceView>();
    let revision4 = true;
    mockIPC((cmd) => (cmd !== "view_reference" ? null : revision4 ? old.promise : reference("urn:a", "New")));
    const element = anchor();
    const hover = new Hover(() => {});
    detach = hover.attach(document);
    const props = reactive({ hover, revision: 4, tagClass: () => "o-1" });
    mountTest(ContextPopup, { target: document.body, props });
    hover.showAt(element, { type: "entity", iri: "urn:a" });
    await settle();
    revision4 = false;
    props.revision = 5;
    await settle();
    expect(document.querySelector(".gpop")?.textContent).toContain("New");
    old.resolve(reference("urn:a", "Old"));
    await settle();
    expect(document.querySelector(".gpop")?.textContent).toContain("New");
    expect(document.querySelector(".gpop")?.textContent).not.toContain("Old");
  });

  it("the_side_popup_takes_no_answer_of_a_target_it_no_longer_shows", async () => {
    const old = deferred<ReferenceView>();
    mockIPC((cmd, args) => (cmd !== "view_reference" ? null : (args as { iri: string }).iri === "urn:a" ? old.promise : reference("urn:b", "Bee")));
    const list = document.createElement("div");
    const row = document.createElement("div");
    document.body.append(list, row);
    const props = reactive<{ target: HoverTarget | null; list: HTMLElement; row: HTMLElement }>({ target: { type: "entity", iri: "urn:a" }, list, row });
    mountTest(SidePopup, { target: document.body, props });
    await settle();
    props.target = { type: "entity", iri: "urn:b" };
    await settle();
    old.resolve(reference("urn:a", "Ay"));
    await settle();
    expect(document.body.textContent).toContain("Bee");
    expect(document.body.textContent).not.toContain("Ay");
  });

  it("the_answers_of_a_project_end_with_it", async () => {
    mockWindows("main");
    mockIPC(() => reference("urn:a", "A"));
    const target: HoverTarget = { type: "entity", iri: "urn:a" };
    await answerFor(target, 4);
    expect(cachedAnswer(target, 4)).not.toBeNull();
    const ws = new Workspace();
    ws.session.end();
    expect(cachedAnswer(target, 4)).toBeNull();
    ws.stop();
  });
});
