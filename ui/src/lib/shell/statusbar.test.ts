import { shownAt } from "../fixtures";
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { flushSync, tick } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import type { TaskStatusDto } from "../api/bindings";
import StatusBar from "./StatusBar.svelte";
import { Workspace } from "./workspace.svelte";
import { cleanUp, mountTest, uiSettingsOf, until } from "../../test/helpers";
import { ProjectSession } from "./session.svelte";
import { uiSettings } from "../settings.svelte";
import { foreign, msg } from "../i18n/i18n.svelte";

afterEach(() => cleanUp());

function task(id: number, title: string, parent: number | null, progress: number | null, cancellable = true): TaskStatusDto {
  return {
    id,
    parent,
    title: foreign(title),
    kind: "Load",
    priority: "High",
    cancellable,
    state: "Running",
    progress,
    step: null,
    eta_ms: null,
    docs: [],
    fetches: null,
  };
}

describe("status bar", () => {
  it("offline_shows_a_notice_that_goes_online", async () => {
    const calls: [string, unknown][] = [];
    mockIPC((cmd, args) => (calls.push([cmd, args]), null), { shouldMockEvents: true });
    mockWindows("main");
    const ws = new Workspace();
    uiSettings.current = uiSettingsOf({ offline: false });
    mountTest(StatusBar, { target: document.body, props: { ws, format: null } });
    flushSync();
    const notice = () => [...document.querySelectorAll<HTMLButtonElement>(".status button")].find((b) => b.textContent?.trim() === "Offline");
    expect(notice()).toBeUndefined();
    uiSettings.current = uiSettingsOf({ offline: true });
    flushSync();
    expect(notice()?.getAttribute("title")).toBe("Go Online");
    notice()?.click();
    await until(() => calls.some(([cmd]) => cmd === "change_ui_setting"));
    expect(calls).toContainEqual(["change_ui_setting", { change: { offline: false } }]);
    uiSettings.current = uiSettingsOf({ offline: false });
    flushSync();
    expect(notice()).toBeUndefined();
  });


  it("status_bar_while_opening", () => {
    mockIPC(() => null, { shouldMockEvents: true });
    mockWindows("main");
    const ws = new Workspace();
    ws.opening = true;
    ws.tasks = [task(1, "Open go", null, 0.5)];
    mountTest(StatusBar, { target: document.body, props: { ws, format: null } });
    flushSync();
    // A skeleton where the current ontology will be, its menu shut; the task that opens the project.
    const current = document.querySelector<HTMLButtonElement>(".curo");
    expect(current?.disabled).toBe(true);
    expect(current?.querySelector(".bone")).not.toBeNull();
    expect(document.querySelector(".task .tt")?.textContent).toBe("Open go");
    expect(document.body.textContent).toContain("UTF-8");
  });

  it("a_running_task_says_how_long_it_still_takes", () => {
    mockIPC(() => null, { shouldMockEvents: true });
    mockWindows("main");
    const ws = new Workspace();
    const running = task(1, "Open go", null, 0.25);
    ws.tasks = [{ ...running, eta_ms: 115_000 }];
    mountTest(StatusBar, { target: document.body, props: { ws, format: null } });
    flushSync();
    const button = document.querySelector<HTMLButtonElement>(".task")!;
    expect(button.title).toContain("about 2 min left");
    button.click();
    flushSync();
    expect(document.querySelector(".trow")?.textContent).toContain("about 2 min left");
    ws.tasks = [{ ...running, eta_ms: 12_000 }];
    flushSync();
    expect(button.title).toContain("less than a minute left");
    ws.tasks = [running];
    flushSync();
    expect(button.title).not.toContain("left");
    expect(document.querySelector(".trow .tt")?.textContent).toBe("Open go");
  });

  it("status_bar_lists_and_cancels_tasks", async () => {
    const cancelled: number[] = [];
    mockIPC(
      (cmd, args) => {
        if (cmd === "cancel_task") cancelled.push((args as { id: number }).id);
        return null;
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    const ws = new Workspace();
    mountTest(StatusBar, { target: document.body, props: { ws, format: null } });
    flushSync();
    expect(document.querySelector(".task")).toBeNull();

    // The most important task with its progress and the number of others; tasks of a group stand behind it.
    ws.tasks = [task(1, "Open go", null, 0.25), task(2, "Load go-base.owl", 1, null), task(3, "Map Source Texts", null, null, false)];
    flushSync();
    const button = document.querySelector<HTMLButtonElement>(".task");
    expect(button?.querySelector(".tt")?.textContent).toBe("Open go");
    expect(button?.querySelector(".more")?.textContent).toBe("+1");
    expect(button?.querySelector<HTMLElement>(".bar .fill")?.style.width).toBe("25%");

    // The list: each with its progress, Cancel where it can be cancelled.
    button?.click();
    flushSync();
    const rows = [...document.querySelectorAll(".trow")];
    expect(rows.map((r) => r.querySelector(".tt")?.textContent)).toEqual(["Open go", "Map Source Texts"]);
    expect(rows[1].querySelector(".bar .pbar")?.classList.contains("indet")).toBe(true);
    expect(rows[1].querySelector("button")).toBeNull();
    rows[0].querySelector<HTMLButtonElement>('[aria-label="Cancel Open go"]')?.click();
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(cancelled).toEqual([1]);
  });

  it("status_bar_shows_the_step_of_the_main_task", () => {
    mockIPC(() => null, { shouldMockEvents: true });
    mockWindows("main");
    const ws = new Workspace();
    mountTest(StatusBar, { target: document.body, props: { ws, format: null } });
    ws.tasks = [{ ...task(1, "Open go", null, 0.4), step: msg("task-step-of", { step: { type: "Message", value: msg("task-load", { file: "go-base.owl" }) }, ended: 7, count: 17 }) }];
    flushSync();
    expect(document.querySelector(".task .tt")?.textContent).toBe("Open go · Load go-base.owl · 7 of 17");
    expect(document.querySelector(".task .more")).toBeNull();
  });

  describe("its popups", () => {
    function withProject(): Workspace {
      mockIPC(() => null, { shouldMockEvents: true });
      mockWindows("main");
      const ws = new Workspace();
      ws.project = {
        revision: 1,
        root: "/p",
        name: "p",
        has_settings: false,
        current: 1,
        documents: [1, 2].map((id) => ({ id, path: shownAt(`/p/${id}.ttl`), key: `${id}.ttl`, name: `o${id}`, format: "Turtle", keeps_text: true, origin: { type: "Project" as const } })),
      };
      ws.current = 1;
      return ws;
    }
    const key = (target: EventTarget, k: string) => target.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true }));

    it("escape_closes_the_current_ontology_menu_and_gives_the_focus_back", async () => {
      const ws = withProject();
      mountTest(StatusBar, { target: document.body, props: { ws, format: null } });
      flushSync();
      const button = document.querySelector<HTMLButtonElement>(".curo")!;
      button.focus();
      button.click();
      flushSync();
      expect(document.querySelector('[role="menu"]')).not.toBeNull();
      // Opened by the pointer: the focus is still on the button, Escape there closes it as well.
      key(button, "Escape");
      flushSync();
      expect(document.querySelector('[role="menu"]')).toBeNull();
      expect(document.activeElement).toBe(button);

      // Opened by the keyboard: the first entry has the focus, the arrows go through the entries.
      button.dispatchEvent(new MouseEvent("click", { detail: 0, bubbles: true }));
      flushSync();
      await tick();
      const items = [...document.querySelectorAll<HTMLButtonElement>('[role="menu"] button.mi')];
      expect(items.length).toBe(2);
      expect(document.activeElement).toBe(items[0]);
      key(items[0], "ArrowDown");
      expect(document.activeElement).toBe(items[1]);
      key(items[1], "Escape");
      flushSync();
      expect(document.querySelector('[role="menu"]')).toBeNull();
      expect(document.activeElement).toBe(button);
    });

    it("escape_closes_the_task_list", () => {
      const ws = withProject();
      ws.tasks = [task(1, "Open go", null, 0.25)];
      mountTest(StatusBar, { target: document.body, props: { ws, format: null } });
      flushSync();
      const button = document.querySelector<HTMLButtonElement>(".task")!;
      button.focus();
      button.click();
      flushSync();
      expect(document.querySelector('[aria-label="Tasks"]')).not.toBeNull();
      key(button, "Escape");
      flushSync();
      expect(document.querySelector('[aria-label="Tasks"]')).toBeNull();
      expect(document.activeElement).toBe(button);
    });

    it("an_open_status_menu_closes_with_its_project", () => {
      const ws = withProject();
      mountTest(StatusBar, { target: document.body, props: { ws, format: null } });
      flushSync();
      document.querySelector<HTMLButtonElement>(".curo")!.click();
      flushSync();
      expect(document.querySelector('[role="menu"]')).not.toBeNull();
      ws.session = new ProjectSession(ws);
      flushSync();
      expect(document.querySelector('[role="menu"]')).toBeNull();
    });
  });
});
