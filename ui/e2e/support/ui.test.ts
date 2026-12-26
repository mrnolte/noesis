// The helpers of the flows that decide whether a test goes on.

import { describe, expect, it } from "vitest";
import { checked, idle, whileChecked } from "./ui";

/** A browser whose status bar, or whose view, shows the text `running` for the first `polls` questions (`Infinity`: always). */
function statusBar(polls: number, running = "Check  Language\nTargets"): WebdriverIO.Browser {
  let asked = 0;
  return {
    $: () => ({ isExisting: async () => asked++ < polls, getProperty: async () => running }),
    // As WebdriverIO: until the condition holds or the time is over, then the message as the error.
    waitUntil: async (condition: () => Promise<boolean>, { timeout, timeoutMsg }: { timeout: number; timeoutMsg: string }) => {
      const end = Date.now() + timeout;
      while (!(await condition())) {
        if (Date.now() > end) throw new Error(timeoutMsg);
        await new Promise((r) => setTimeout(r, 1));
      }
    },
  } as unknown as WebdriverIO.Browser;
}

describe("idle", () => {
  it("a_task_that_never_ends_fails_and_is_named", async () => {
    await expect(idle(statusBar(Infinity), 20)).rejects.toThrow("a task still shows after 0 s: Check Language Targets");
  });

  it("a_window_that_is_gone_is_no_running_task", async () => {
    const gone = { ...statusBar(Infinity), waitUntil: () => Promise.reject(new Error("no such window")) } as unknown as WebdriverIO.Browser;
    await expect(idle(gone, 20)).rejects.toThrow("no such window");
  });

  it("a_task_that_ends_in_time_is_waited_for", async () => {
    await expect(idle(statusBar(3), 5_000)).resolves.toBeUndefined();
  });
});

describe("checked", () => {
  it("a_view_that_is_still_checked_is_waited_for", async () => {
    let asked = 0;
    const view = { ...statusBar(0), $: () => ({ isExisting: async () => ++asked <= 3 }) } as unknown as WebdriverIO.Browser;
    await checked(view, 5_000);
    expect(asked).toBe(4);
  });

  it("a_check_of_a_view_that_never_ends_fails", async () => {
    await expect(checked(statusBar(Infinity), 20)).rejects.toThrow("the view is still being checked");
  });
});

describe("whileChecked", () => {
  /** A view that is being checked as long as `busy` says so. */
  const view = (busy: () => boolean) => ({ ...statusBar(0), $: () => ({ isExisting: async () => busy() }) }) as unknown as WebdriverIO.Browser;

  it("what_was_taken_while_a_check_began_fails", async () => {
    let running = false;
    await expect(whileChecked(view(() => running), async () => (running = true))).rejects.toThrow("a check began");
  });

  it("a_quiet_view_gives_what_was_taken", async () => {
    let taken = 0;
    await expect(whileChecked(view(() => false), async () => ++taken)).resolves.toBe(1);
  });
});
