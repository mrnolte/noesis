// The helpers of the flows that decide whether a test goes on.

import { afterEach, describe, expect, it, vi } from "vitest";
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

  it("a_lookup_that_fails_once_is_asked_anew", async () => {
    let lookups = 0;
    const bar = {
      ...statusBar(0),
      // As WebdriverIO: a failed lookup fails every later question to the element it gave.
      $: () => {
        const failed = ++lookups === 1;
        return { isExisting: async () => (failed ? Promise.reject(new Error("stale element")) : false) };
      },
      waitUntil: (condition: () => Promise<boolean>) => vi.waitUntil(() => condition().catch(() => false), { timeout: 200, interval: 1 }),
    } as unknown as WebdriverIO.Browser;
    await expect(idle(bar, 200)).resolves.toBeUndefined();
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
  afterEach(() => (document.body.innerHTML = ""));

  /** A browser whose page is the one of this test. */
  const page = {
    execute: async (run: (...args: unknown[]) => unknown, ...args: unknown[]) => run(...args),
    $: (selector: string) => ({ isExisting: async () => document.querySelector(selector) !== null }),
    waitUntil: (condition: () => Promise<boolean>) => vi.waitUntil(condition),
  } as unknown as WebdriverIO.Browser;
  const mark = '<span aria-label="Checking"></span>';
  const task = '<button title="Running Tasks">Check</button>';
  /** The page shows `html` for a moment. */
  const flash = async (html: string) => {
    document.body.innerHTML = html;
    await new Promise((r) => setTimeout(r, 1));
    document.body.innerHTML = "";
  };

  it("what_was_taken_while_a_check_began_fails", async () => {
    await expect(whileChecked(page, async () => (document.body.innerHTML = mark))).rejects.toThrow("a check ran");
  });

  it("a_check_or_a_task_that_began_and_ended_while_the_picture_was_taken_fails", async () => {
    await expect(whileChecked(page, () => flash(mark))).rejects.toThrow("a check ran");
    await expect(whileChecked(page, () => flash(task))).rejects.toThrow("a task ran");
  });

  it("a_check_that_follows_a_task_fails_as_a_check", async () => {
    let taken = 0;
    const taking = whileChecked(page, async () => {
      taken++;
      await flash(task);
      await flash(mark);
    });
    await expect(taking).rejects.toThrow("a check ran");
    expect(taken).toBe(1);
  });

  it("the_picture_is_taken_again_once_the_view_is_checked", async () => {
    // What the task brought begins a check.
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {
      document.body.innerHTML = mark;
      setTimeout(() => (document.body.innerHTML = ""), 20);
    });
    let taken = 0;
    await whileChecked(page, async () => {
      if (++taken === 1) await flash(task);
    });
    expect(taken).toBe(2);
    warn.mockRestore();
  });

  it("after_a_task_the_picture_is_taken_again_twice_at_most_and_after_a_check_not", async () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    /** Takes with `html` showing in the first `busy` attempts: how many there were. */
    const attempts = async (busy: number, html: string) => {
      let taken = 0;
      await whileChecked(page, async () => {
        if (++taken <= busy) await flash(html);
      }).catch(() => (taken = -taken));
      return taken;
    };
    expect(await attempts(1, task)).toBe(2);
    expect(warn).toHaveBeenCalledTimes(1);
    expect(await attempts(2, task)).toBe(3);
    expect(await attempts(3, task)).toBe(-3);
    expect(await attempts(1, mark)).toBe(-1);
    warn.mockRestore();
  });

  it("a_quiet_view_gives_what_was_taken", async () => {
    document.body.innerHTML = "<p>Quiet</p>";
    let taken = 0;
    await expect(whileChecked(page, async () => ++taken)).resolves.toBe(1);
    // What shows afterwards belongs to no picture.
    await flash(mark);
    await expect(whileChecked(page, async () => ++taken)).resolves.toBe(2);
  });

  it("a_picture_that_fails_says_why_itself", async () => {
    await expect(whileChecked(page, () => Promise.reject(new Error("no picture")))).rejects.toThrow("no picture");
  });
});
