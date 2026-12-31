// Messages as popups at the bottom left and in the Notifications tool window, with quick fixes.

import { shownAt } from "../fixtures";
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { flushSync } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { CoreError } from "../api/core";
import NotificationsTool from "../tools/NotificationsTool.svelte";
import { ToolLayout } from "../tools/layout.svelte";
import Balloons from "./Balloons.svelte";
import { Notifications } from "./notifications.svelte";
import { Workspace } from "./workspace.svelte";
import { cleanUp, mountTest, noticeText, uiSettingsOf, unmountTest } from "../../test/helpers";
import { uiSettings } from "../settings.svelte";
import { foreign, worded } from "../i18n/i18n.svelte";

/** The user's settings of these tests, with times of their own. */
const INFO_SHOWS_MS = 7000;
beforeEach(() => {
  uiSettings.current = uiSettingsOf({ infoMs: INFO_SHOWS_MS });
});

let component: ReturnType<typeof mountTest> | null = null;

afterEach(() =>
  cleanUp({
    afterUnmount: () => {
      vi.useRealTimers();
    },
  }),
);

function texts(selector: string): string[] {
  return [...document.querySelectorAll(selector)].map((e) => (e.textContent ?? "").replace(/\s+/g, " ").trim());
}

describe("notifications", () => {
  it("an_info_closes_after_the_time_of_the_settings_and_stays_without_them", () => {
    vi.useFakeTimers();
    const n = new Notifications();
    const timed = n.add("info", foreign("Timed"));
    vi.advanceTimersByTime(INFO_SHOWS_MS - 1);
    expect(n.list.find((x) => x.id === timed.id)?.shown).toBe(true);
    vi.advanceTimersByTime(1);
    expect(n.list.find((x) => x.id === timed.id)?.shown).toBe(false);
    uiSettings.current = null;
    const kept = n.add("info", foreign("Kept"));
    vi.advanceTimersByTime(INFO_SHOWS_MS * 10);
    expect(n.list.find((x) => x.id === kept.id)?.shown).toBe(true);
  });

  it("a_held_popup_pushed_out_by_newer_ones_is_held_no_longer", async () => {
    vi.useFakeTimers();
    const n = new Notifications();
    const old = n.add("info", foreign("Old"));
    component = mountTest(Balloons, { target: document.body, props: { notifications: n } });
    flushSync();
    document.querySelector(".balloon")!.dispatchEvent(new MouseEvent("mouseenter"));
    // Three newer ones take its place without the pointer leaving it.
    for (let i = 0; i < 3; i++) n.add("warning", foreign(`W${i}`));
    flushSync();
    expect(texts(".balloon .text")).not.toContain("Old");
    vi.advanceTimersByTime(INFO_SHOWS_MS);
    expect(n.list.find((x) => x.id === old.id)?.shown).toBe(false);
  });

  it("an_unmounted_held_popup_is_held_no_longer_and_one_never_held_keeps_its_time", async () => {
    vi.useFakeTimers();
    const n = new Notifications();
    const other = n.add("info", foreign("Other"));
    const held = n.add("info", foreign("Held"));
    component = mountTest(Balloons, { target: document.body, props: { notifications: n } });
    flushSync();
    document.querySelectorAll(".balloon")[1].dispatchEvent(new MouseEvent("mouseenter"));
    vi.advanceTimersByTime(INFO_SHOWS_MS / 2);
    await unmountTest(component);
    component = null;
    // The other one keeps the time it had; the held one runs its time from the unmount on.
    vi.advanceTimersByTime(INFO_SHOWS_MS / 2);
    expect(n.list.find((x) => x.id === other.id)?.shown).toBe(false);
    expect(n.list.find((x) => x.id === held.id)?.shown).toBe(true);
    vi.advanceTimersByTime(INFO_SHOWS_MS / 2);
    expect(n.list.find((x) => x.id === held.id)?.shown).toBe(false);
  });

  it("the_sign_of_a_message_says_how_serious_it_is", () => {
    const n = new Notifications();
    for (const kind of ["info", "warning", "error"] as const) n.add(kind, foreign(kind));
    component = mountTest(Balloons, { target: document.body, props: { notifications: n } });
    flushSync();
    const named = [...document.querySelectorAll(".balloon")].map((b) => [b.querySelector(".text")?.textContent?.trim(), b.querySelector('[role="img"]')?.getAttribute("aria-label")]);
    expect(Object.fromEntries(named)).toEqual({ info: "Info", warning: "Warning", error: "Error" });
  });

  it("the_list_of_messages_says_how_serious_each_is", () => {
    const ws = new Workspace();
    ws.notifications.add("error", foreign("Failed"));
    component = mountTest(NotificationsTool, { target: document.body, props: { ws, layout: new ToolLayout() } });
    flushSync();
    expect(document.querySelector('.item [role="img"]')?.getAttribute("aria-label")).toBe("Error");
    ws.stop();
  });

  it("same_message_counts_up", () => {
    const n = new Notifications();
    n.add("warning", foreign("Auto-Save Failed: a.ttl"));
    n.add("warning", foreign("Auto-Save Failed: a.ttl"));
    expect(n.list).toHaveLength(1);
    expect(n.list[0].count).toBe(2);
    n.add("warning", foreign("Other"));
    n.add("warning", foreign("Auto-Save Failed: a.ttl"));
    expect(n.list.map((x) => worded(x.text))).toEqual(["Auto-Save Failed: a.ttl", "Other", "Auto-Save Failed: a.ttl"]);
    expect(n.unread).toBe(3);
    n.markRead();
    expect(n.unread).toBe(0);
  });

  it("a_message_that_waits_for_its_names_counts_as_unread_once_it_shows", async () => {
    const n = new Notifications();
    let named!: () => void;
    n.add("warning", foreign("There"));
    n.add("warning", foreign("On its way"), [], new Promise<void>((resolve) => (named = resolve)));
    expect(n.unread).toBe(1);
    // Nobody saw it in the list yet.
    n.markRead();
    expect(n.unread).toBe(0);
    named();
    await vi.waitFor(() => expect(n.unread).toBe(1));
  });

  it("info_goes_errors_stay", () => {
    vi.useFakeTimers();
    const n = new Notifications();
    const info = n.add("info", foreign("External Changes Applied"));
    const held = n.add("info", foreign("Held"));
    const error = n.add("error", foreign("Refused"));
    n.hold(held.id, true);
    vi.advanceTimersByTime(INFO_SHOWS_MS + 10);
    expect(n.balloons.map((x) => x.id)).toEqual([error.id, held.id]);
    // Left: it goes after a while too.
    n.hold(held.id, false);
    vi.advanceTimersByTime(INFO_SHOWS_MS + 10);
    expect(n.balloons.map((x) => x.id)).toEqual([error.id]);
    // Gone from the popups, kept for the tool window.
    expect(n.list.map((x) => x.id)).toEqual([error.id, held.id, info.id]);
    n.dismiss(error.id);
    expect(n.balloons).toEqual([]);
    n.clear();
    expect(n.list).toEqual([]);
  });

  it("balloons_stack_with_more_and_actions", () => {
    const n = new Notifications();
    let more = 0;
    let fixed = 0;
    n.add("warning", foreign("First"));
    n.add("info", foreign("Second"));
    n.add("error", foreign("Third"));
    n.add("warning", foreign("Fourth"), [
      { label: foreign("Show Details"), run: () => fixed++ },
      { label: foreign("Copy"), run: () => {} },
    ]);
    component = mountTest(Balloons, { target: document.body, props: { notifications: n, onmore: () => more++ } });
    flushSync();
    // The newest three, newest at the bottom; the others counted above them.
    expect(texts(".balloon .text")).toEqual(["Second", "Third", "Fourth"]);
    const button = document.querySelector<HTMLButtonElement>(".balloons .more");
    expect(button?.textContent).toBe("+1 More");
    button?.click();
    expect(more).toBe(1);
    // The quick fix first, as a link; running it closes the popup.
    const fix = document.querySelector<HTMLButtonElement>(".balloon:last-child .act.fix");
    expect(fix?.textContent).toBe("Show Details");
    fix?.click();
    flushSync();
    expect(fixed).toBe(1);
    expect(texts(".balloon .text")).toEqual(["First", "Second", "Third"]);
    document.querySelector<HTMLButtonElement>(".balloon:last-child .close")?.click();
    flushSync();
    expect(texts(".balloon .text")).toEqual(["First", "Second"]);
    expect(document.querySelector(".balloons .more")).toBeNull();
    expect(document.querySelector(".balloon.warning")?.getAttribute("role")).toBe("alert");
  });

  it("errors_offer_quick_fixes", async () => {
    mockWindows("main");
    // Which document the file is and whether it lies in the project, the core says.
    mockIPC((cmd) => (cmd === "file_target" ? { type: "Document", doc: 3 } : cmd === "paths_below" ? [true] : null));
    const ws = new Workspace();
    ws.project = {
      revision: 1,
      root: "/p",
      documents: [{ id: 3, path: shownAt("/p/mfg.ttl"), key: "mfg.ttl", name: "", format: "Turtle", keeps_text: true, origin: { type: "Project" } }],
      current: 3,
      name: "p",
      has_settings: true,
    };
    const shown: string[] = [];
    ws.shell = {
      maximized: () => false,
      toggleMaximized: () => {},
      selectInProject: () => {},
      selectFileInProject: (path) => void shown.push(path),
      selectInEntities: () => {},
    };
    ws.report(
      new CoreError({ diagnostics: [], code: "SyntaxError", message: foreign("/p/mfg.ttl has a syntax error in line 3; fix it first"), rejection: null, field: null, unsaved: null, path: "/p/mfg.ttl", declarations: null, disk: null }),
    );
    const error = ws.notifications.balloons[0];
    expect(error.kind).toBe("error");
    expect(ws.error).toBe("/p/mfg.ttl has a syntax error in line 3; fix it first");
    await vi.waitFor(() => expect(error.actions.map((a) => worded(a.label))).toEqual(["Open", "Show in Project", "Copy"]));
    ws.notifications.run(error.id, error.actions[0]);
    expect(ws.tab(ws.active)?.target).toEqual({ type: "ontology", doc: 3 });
    expect(ws.error).toBe("");
    error.actions[1].run();
    expect(shown).toEqual(["/p/mfg.ttl"]);
    // Without a path: only the message to copy.
    ws.report(new Error("Something"));
    expect(ws.notifications.balloons[0].actions.map((a) => worded(a.label))).toEqual(["Copy"]);
    // A notice with an action keeps it as its quick fix.
    let details = 0;
    ws.notify({ kind: "warning", text: foreign("Auto-Save Failed: a.ttl"), action: () => details++ });
    expect(noticeText(ws)).toBe("Auto-Save Failed: a.ttl");
    ws.notice?.action?.();
    expect(details).toBe(1);
  });

  it("notifications_tool_lists_and_clears", () => {
    mockWindows("main");
    const ws = new Workspace();
    ws.notify({ kind: "info", text: foreign("External Changes Applied: o.ttl") });
    ws.report(new Error("Refused"));
    expect(ws.notifications.unread).toBe(2);
    component = mountTest(NotificationsTool, { target: document.body, props: { ws, layout: new ToolLayout() } });
    flushSync();
    expect(texts('[data-tool="notifications"] .item .text')).toEqual(["Refused", "External Changes Applied: o.ttl"]);
    // Shown: read.
    expect(ws.notifications.unread).toBe(0);
    document.querySelector<HTMLButtonElement>('[data-tool="notifications"] [aria-label="Clear All"]')?.click();
    flushSync();
    expect(texts('[data-tool="notifications"] .empty')).toEqual(["No Notifications"]);
  });
});
