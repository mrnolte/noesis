import { emit } from "@tauri-apps/api/event";
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { afterEach, describe, expect, it } from "vitest";
import type { SplashEvent } from "../lib/api/bindings";
import { cleanUp, mountTest, until } from "../test/helpers";
import { msg } from "../lib/i18n/i18n.svelte";
import Splash from "./Splash.svelte";

afterEach(() => cleanUp());

/** The start window, whose app answers `state` when asked. */
function splash(state: () => SplashEvent | Promise<SplashEvent>) {
  mockWindows("splash");
  mockIPC((cmd) => (cmd === "splash_state" ? state() : null), { shouldMockEvents: true });
  mountTest(Splash, { target: document.body });
}

const alert = () => document.querySelector('[role="alert"]');

describe("start window", () => {
  it("start_that_gave_up_before_the_page_shows_its_error", async () => {
    splash(() => ({ step: msg("app-step-interface"), failed: true }));
    await until(() => alert() !== null);
    expect(alert()?.textContent).toContain("Loading Interface…");
    expect(document.querySelector("button")?.textContent).toBe("Close");
  });

  it("event_heard_while_asking_wins_over_the_older_answer", async () => {
    let answer: (state: SplashEvent) => void = () => {};
    splash(() => new Promise((resolve) => (answer = resolve)));
    await until(() => document.body.textContent?.includes("Starting Core…") ?? false);
    // The start gives up while the page asks; the answer it gets was taken before.
    await emit("splash-event", { step: msg("app-step-interface"), failed: true });
    await until(() => alert() !== null);
    answer({ step: msg("app-step-core"), failed: false });
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(alert()?.textContent).toContain("Loading Interface…");
  });
});
