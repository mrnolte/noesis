import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanUp, stubClipboard } from "../test/helpers";
import { copyText } from "./clipboard";
import { CopiedMark } from "./row/copied.svelte";

afterEach(async () => {
  vi.useRealTimers();
  await cleanUp();
});

describe("clipboard", () => {
  it("copy_says_whether_the_text_is_there_and_why_not", async () => {
    const copied = stubClipboard();
    expect(await copyText("a", () => {})).toBe(true);
    expect(copied).toEqual(["a"]);
    stubClipboard(new Error("Denied"));
    const fail = vi.fn();
    expect(await copyText("b", fail)).toBe(false);
    expect(fail).toHaveBeenCalledWith(new Error("Denied"));
  });

  it("the_check_mark_shows_only_after_a_copy_and_for_a_moment", async () => {
    vi.useFakeTimers();
    const mark = new CopiedMark();
    stubClipboard(new Error("Denied"));
    await mark.copy("a");
    expect(mark.shown).toBe(false);
    stubClipboard();
    await mark.copy("a");
    expect(mark.shown).toBe(true);
    vi.advanceTimersByTime(1000);
    // A second copy starts the moment anew.
    await mark.copy("a");
    vi.advanceTimersByTime(1000);
    expect(mark.shown).toBe(true);
    vi.advanceTimersByTime(300);
    expect(mark.shown).toBe(false);
  });

  it("a_copy_that_ends_after_a_newer_one_or_after_stop_changes_nothing", async () => {
    vi.useFakeTimers();
    const mark = new CopiedMark();
    stubClipboard();
    let release = () => {};
    vi.spyOn(navigator.clipboard, "writeText").mockImplementationOnce(() => new Promise((resolve) => (release = resolve)));
    const first = mark.copy("a");
    await mark.copy("b");
    expect(mark.shown).toBe(true);
    vi.advanceTimersByTime(1000);
    release();
    await first;
    // The moment of the newest copy ends as it would alone: the older one that ended later starts none of its own.
    expect(mark.shown).toBe(true);
    vi.advanceTimersByTime(200);
    expect(mark.shown).toBe(false);
    await mark.copy("b");
    expect(mark.shown).toBe(true);
    const late = mark.copy("c");
    mark.stop();
    await late;
    expect(mark.shown).toBe(false);
    vi.advanceTimersByTime(2000);
    expect(mark.shown).toBe(false);
  });
});
