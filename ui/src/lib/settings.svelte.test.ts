import { afterEach, describe, expect, it, vi } from "vitest";
import type { UiSettingsDto } from "./api/bindings";
import { followUiSettings, uiSettings } from "./settings.svelte";
import { uiSettingsOf } from "../test/helpers";

const shell = vi.hoisted(() => ({
  answer: undefined as undefined | ((value: UiSettingsDto) => void),
  fail: undefined as undefined | ((err: unknown) => void),
  heard: undefined as undefined | ((event: { payload: UiSettingsDto }) => void),
  registered: undefined as undefined | ((unlisten: () => void) => void),
  unlisten: vi.fn(),
  asked: vi.fn(),
}));
vi.mock("@tauri-apps/api/webviewWindow", () => ({ getCurrentWebviewWindow: () => ({}) }));
vi.mock("./api/bindings", () => ({
  commands: {
    uiSettings: () =>
      new Promise<UiSettingsDto>((resolve, reject) => {
        shell.asked();
        shell.answer = resolve;
        shell.fail = reject;
      }),
  },
  events: {
    uiSettingsChangedEvent: () => ({
      listen: (handler: (event: { payload: UiSettingsDto }) => void) => {
        shell.heard = handler;
        return new Promise<() => void>((resolve) => (shell.registered = resolve));
      },
    }),
  },
}));

afterEach(() => {
  delete document.documentElement.dataset.theme;
  delete document.documentElement.dataset.motion;
  uiSettings.current = null;
  vi.clearAllMocks();
});

const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

/** The listener of the page is registered; the first question follows. */
async function listening() {
  shell.registered?.(shell.unlisten);
  await settle();
}

describe("following the user's settings", () => {
  it("asks_only_once_it_listens", async () => {
    followUiSettings();
    await settle();
    expect(shell.asked).not.toHaveBeenCalled();
    await listening();
    expect(shell.asked).toHaveBeenCalledOnce();
  });

  it("the_first_answer_applies_the_kept_settings", async () => {
    const { first } = followUiSettings();
    await listening();
    const kept = uiSettingsOf({ theme: "Dark", tooltipMs: 100 });
    shell.answer?.(kept);
    await first;
    expect(document.documentElement.dataset.theme).toBe("dark");
    expect(uiSettings.current).toEqual(kept);
  });

  it("the_page_names_its_language", async () => {
    const { first } = followUiSettings();
    await listening();
    shell.answer?.(uiSettingsOf({ language: "German" }));
    await first;
    expect(document.documentElement.lang).toBe("de");
    shell.heard?.({ payload: uiSettingsOf({ language: "English" }) });
    expect(document.documentElement.lang).toBe("en");
  });

  it("the_page_moves_only_while_animations_are_on", async () => {
    const { first } = followUiSettings();
    await listening();
    shell.answer?.(uiSettingsOf({ animations: false }));
    await first;
    expect(document.documentElement.dataset.motion).toBe("off");
    shell.heard?.({ payload: uiSettingsOf({ animations: true }) });
    expect(document.documentElement.dataset.motion).toBeUndefined();
  });

  it("an_answer_after_stopping_does_nothing", async () => {
    const { stop } = followUiSettings();
    await listening();
    stop();
    shell.answer?.(uiSettingsOf({ theme: "Dark" }));
    await settle();
    expect(document.documentElement.dataset.theme).toBeUndefined();
    expect(uiSettings.current).toBeNull();
  });

  it("a_change_heard_after_stopping_does_nothing", async () => {
    const { stop } = followUiSettings();
    stop();
    // The listener is registered only now, after the stop: it is let go at once, and what it hears meanwhile counts not.
    shell.heard?.({ payload: uiSettingsOf({ theme: "Light" }) });
    shell.registered?.(shell.unlisten);
    await settle();
    expect(shell.unlisten).toHaveBeenCalledOnce();
    expect(shell.asked).not.toHaveBeenCalled();
    expect(document.documentElement.dataset.theme).toBeUndefined();
    expect(uiSettings.current).toBeNull();
  });

  it("a_change_heard_before_the_first_answer_wins", async () => {
    const { first } = followUiSettings();
    await listening();
    const heard = uiSettingsOf({ theme: "Light", offline: true });
    shell.heard?.({ payload: heard });
    await first;
    shell.answer?.(uiSettingsOf({ theme: "Dark" }));
    await settle();
    expect(document.documentElement.dataset.theme).toBe("light");
    expect(uiSettings.current).toEqual(heard);
  });

  it("a_failed_first_answer_fails_the_wait_and_a_later_change_still_counts", async () => {
    const { first } = followUiSettings();
    await listening();
    shell.fail?.(new Error("gone"));
    await expect(first).rejects.toThrow("gone");
    expect(uiSettings.current).toBeNull();
    const heard = uiSettingsOf({ theme: "Dark" });
    shell.heard?.({ payload: heard });
    expect(uiSettings.current).toEqual(heard);
  });
});
