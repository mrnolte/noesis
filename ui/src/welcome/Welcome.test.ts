import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { flushSync, tick } from "svelte";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import type { RecentProject } from "../lib/api/bindings";
import Welcome from "./Welcome.svelte";
import { app } from "../lib/actions/platform.svelte";
import { uiSettings } from "../lib/settings.svelte";
import { cleanUp, mountTest, pressAt, uiSettingsOf, until } from "../test/helpers";
import { foreign } from "../lib/i18n/i18n.svelte";
import { knownGap } from "../test/known";

beforeEach(() => {
  app.info = { version: "0.1.0", platform: "windows", developer: false };
});
afterEach(() => cleanUp());

function recent(path: string, missing = false): RecentProject {
  return { path, name: path.split("/").pop() ?? path, folder: true, opened_ms: Date.now() - 60_000, missing };
}

/** The welcome window with `projects` as the recent ones; every call recorded. */
function welcome(projects: RecentProject[], answers: Record<string, unknown> = {}, list: () => unknown = () => projects) {
  const calls: [string, unknown][] = [];
  mockWindows("welcome");
  mockIPC(
    (cmd, args) => {
      calls.push([cmd, args]);
      if (cmd === "recent_projects") return list();
      const answer = answers[cmd] ?? null;
      return typeof answer === "function" ? answer() : answer;
    },
    { shouldMockEvents: true },
  );
  mountTest(Welcome, { target: document.body });
  return calls;
}

function rows(): string[] {
  return [...document.querySelectorAll(".wproj .wpn")].map((e) => e.textContent ?? "");
}

function search(text: string) {
  const input = document.querySelector<HTMLInputElement>('input[placeholder="Search Projects"]');
  if (!input) throw new Error("no search field");
  input.value = text;
  input.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
  return input;
}

describe("welcome window", () => {
  it("lists_recent_projects_and_marks_missing_ones", async () => {
    welcome([recent("/work/acme-mfg"), recent("/work/go", true)]);
    await until(() => rows().length === 2);
    expect(rows()).toEqual(["acme-mfg", "go"]);
    const gone = document.querySelectorAll<HTMLButtonElement>(".wproj")[1];
    expect(gone.getAttribute("aria-disabled")).toBe("true");
    expect(gone.textContent).toContain("Not Found");
    expect(document.body.textContent).toContain("0.1.0");
  });

  it("search_and_enter_open_the_first_openable_match", async () => {
    const calls = welcome([recent("/work/go", true), recent("/work/acme-mfg"), recent("/data/pizza.owl")]);
    await until(() => rows().length === 3);
    const input = search("work");
    expect(rows()).toEqual(["go", "acme-mfg"]);
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    await until(() => calls.some(([cmd]) => cmd === "open_from_welcome"));
    expect(calls).toContainEqual(["open_from_welcome", { path: "/work/acme-mfg" }]);
    search("nothing");
    expect(document.body.textContent).toContain("No Matching Projects");
  });

  it("escape_clears_the_search", async () => {
    welcome([recent("/work/go"), recent("/work/acme-mfg")]);
    await until(() => rows().length === 2);
    const input = search("acme");
    pressAt(input, { key: "Escape" });
    flushSync();
    await knownGap("the search after Escape", () => expect(input.value, "the search after Escape").toBe(""));
  });

  it("enter_during_composition_opens_no_project", async () => {
    const calls = welcome([recent("/work/acme-mfg")]);
    await until(() => rows().length === 1);
    const input = search("acme");
    // The Enter that confirms a composition; some systems report it only as key code 229.
    for (const init of [{ isComposing: true }, { keyCode: 229 }]) {
      const enter = pressAt(input, { key: "Enter", ...init });
      expect(enter.defaultPrevented).toBe(false);
    }
    await tick();
    expect(calls.some(([cmd]) => cmd === "open_from_welcome")).toBe(false);
  });

  it("click_opens_and_x_forgets", async () => {
    const calls = welcome([recent("/work/acme-mfg"), recent("/work/go", true)]);
    await until(() => rows().length === 2);
    document.querySelectorAll<HTMLButtonElement>(".wproj")[0].click();
    await until(() => calls.some(([cmd]) => cmd === "open_from_welcome"));
    // A missing project does not open, it can only go.
    document.querySelectorAll<HTMLButtonElement>(".wproj")[1].click();
    await tick();
    expect(calls.filter(([cmd]) => cmd === "open_from_welcome").length).toBe(1);
    document.querySelector<HTMLButtonElement>('[aria-label="Remove go from Recent Projects"]')?.click();
    await until(() => calls.some(([cmd]) => cmd === "forget_recent"));
    expect(calls).toContainEqual(["forget_recent", { path: "/work/go" }]);
  });

  it("open_uses_the_native_dialog", async () => {
    const calls = welcome([], { choose_project: "/data/pizza.owl" });
    await tick();
    expect(document.body.textContent).toContain("No Recent Projects");
    [...document.querySelectorAll("button")].find((b) => b.textContent?.trim() === "Open")?.click();
    await until(() => calls.some(([cmd]) => cmd === "open_from_welcome"));
    expect(calls).toContainEqual(["open_from_welcome", { path: "/data/pizza.owl" }]);
  });

  it("ctrl_o_or_command_o_opens_by_system", async () => {
    const press = (init: KeyboardEventInit) => window.dispatchEvent(new KeyboardEvent("keydown", { key: "o", code: "KeyO", cancelable: true, ...init }));
    const opened = (calls: [string, unknown][]) => calls.filter(([cmd]) => cmd === "choose_project").length;
    const calls = welcome([]);
    await tick();
    press({ ctrlKey: true });
    await until(() => opened(calls) === 1);
    // On macOS ⌘O; Ctrl+O is another key there.
    app.info = { ...app.info, platform: "macos" };
    press({ ctrlKey: true });
    press({ metaKey: true });
    await until(() => opened(calls) === 2);
    await tick();
    expect(opened(calls)).toBe(2);
  });

  it("failed_opening_says_why", async () => {
    welcome([], { welcome_error: foreign("/b: access denied") });
    await until(() => document.querySelector('[role="alert"]') !== null);
    expect(document.querySelector('[role="alert"]')?.textContent).toContain("/b: access denied");
  });

  it("the_reason_shows_also_without_the_recent_projects", async () => {
    // The window stays until its page has read the reason.
    welcome([], { welcome_error: foreign("/b: access denied") }, () => Promise.reject("no list"));
    await until(() => document.querySelector('[role="alert"]') !== null);
    expect(document.querySelector('[role="alert"]')?.textContent).toContain("/b: access denied");
  });

  it("customize_sets_the_theme", async () => {
    const calls = welcome([]);
    await tick();
    [...document.querySelectorAll("button")].find((b) => b.textContent?.trim() === "Customize")?.click();
    flushSync();
    [...document.querySelectorAll<HTMLButtonElement>('[role="radio"]')].find((b) => b.textContent?.includes("Islands Light"))?.click();
    await until(() => calls.some(([cmd]) => cmd === "change_ui_setting"));
    expect(calls).toContainEqual(["change_ui_setting", { change: { theme: "Light" } }]);
    // The choice shows once the settings come back with it.
    uiSettings.current = uiSettingsOf({ theme: "Light" });
    await until(() => document.querySelector('[role="radio"][aria-checked="true"]')?.textContent?.includes("Islands Light") === true);
  });

  it("a_theme_that_cannot_be_set_says_why", async () => {
    welcome([], { change_ui_setting: () => Promise.reject({ code: "Io", message: foreign("settings.toml: access denied") }) });
    await tick();
    [...document.querySelectorAll<HTMLButtonElement>(".wn")].find((b) => b.textContent === "Customize")?.click();
    await until(() => document.querySelector('[title="Use Islands Light"]') !== null);
    document.querySelector<HTMLButtonElement>('[title="Use Islands Light"]')?.click();
    await until(() => document.querySelector('[role="alert"]') !== null);
    expect(document.querySelector('[role="alert"]')?.textContent).toContain("settings.toml: access denied");
  });
});

describe("learn", () => {
  const learn = () => [...document.querySelectorAll<HTMLButtonElement>("nav button")].find((b) => b.textContent === "Learn");

  it("learn_opens_the_website_from_the_welcome_window", async () => {
    app.info = { ...app.info, developer: true };
    const refuse = () => {
      throw { diagnostics: [], code: "Other", message: foreign("no browser"), rejection: null, field: null, unsaved: null, path: null };
    };
    const calls = welcome([], { open_link: refuse });
    // What the window asks for when it opens comes first.
    await until(() => calls.some(([cmd]) => cmd === "welcome_error"));
    await tick();
    learn()?.click();
    await until(() => calls.some(([cmd]) => cmd === "open_link"));
    expect(calls).toContainEqual(["open_link", { href: "http://127.0.0.1:4321/noesis/" }]);
    await until(() => document.querySelector('[role="alert"]')?.textContent?.includes("no browser") === true);
  });

  it("learn_is_hidden_without_a_website", () => {
    welcome([]);
    flushSync();
    expect(learn()).toBeUndefined();
  });
});
