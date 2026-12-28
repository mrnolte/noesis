import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { afterEach, describe, expect, it, vi } from "vitest";
import { uiSettings } from "../settings.svelte";
import { cleanUp, uiSettingsOf, until } from "../../test/helpers";
import Logo from "./Logo.svelte";
import { startPage } from "./page";

afterEach(() => cleanUp());

/** A page whose app answers the settings once `answer` is called; `null` fails the answer. */
function page() {
  const logged: unknown[] = [];
  let answer: (settings: ReturnType<typeof uiSettingsOf> | null) => void = () => {};
  const answered = new Promise<ReturnType<typeof uiSettingsOf> | null>((resolve) => (answer = resolve));
  mockWindows("main");
  mockIPC(
    async (cmd, args) => {
      if (cmd === "log_ui_error") logged.push(args);
      if (cmd !== "ui_settings") return null;
      const settings = await answered;
      if (settings === null) throw new Error("gone");
      return settings;
    },
    { shouldMockEvents: true },
  );
  document.body.innerHTML = '<div id="app"></div>';
  startPage(Logo);
  return { answer, logged, app: () => document.getElementById("app")?.childElementCount ?? 0 };
}

describe("starting a page", () => {
  it("a_page_mounts_once_it_has_the_settings", async () => {
    const { answer, app } = page();
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(app()).toBe(0);
    const settings = uiSettingsOf({ autoSave: { onFocusLoss: false, afterIdle: 5 } });
    answer(settings);
    await until(() => app() > 0);
    expect(uiSettings.current).toEqual(settings);
  });

  it("a_page_mounts_also_when_the_settings_fail", async () => {
    const { answer, app, logged } = page();
    answer(null);
    await until(() => app() > 0);
    expect(uiSettings.current).toBeNull();
    await until(() => logged.length > 0);
    expect(logged).toEqual([{ error: expect.objectContaining({ type: "Fault", source: "Settings", kind: "Error" }) }]);
  });

  it("a_page_mounts_also_when_the_settings_do_not_come", async () => {
    vi.useFakeTimers();
    try {
      const { app, logged } = page();
      await vi.advanceTimersByTimeAsync(4999);
      expect(app()).toBe(0);
      await vi.advanceTimersByTimeAsync(1);
      expect(app()).toBeGreaterThan(0);
      expect(logged).toEqual([{ error: expect.objectContaining({ type: "Fault", source: "Settings", kind: "Timeout" }) }]);
    } finally {
      vi.useRealTimers();
    }
  });
});
