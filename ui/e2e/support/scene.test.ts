// How the picture of a scene is taken, without the app.

import { afterEach, expect, it, vi } from "vitest";
import type { Verdict } from "./compare";
import { settledVerdict, withoutPointer } from "./scene";

afterEach(() => vi.restoreAllMocks());

const MISMATCH: Verdict = { kind: "mismatch", mismatched: 297, current: "c.png", diff: "d.png", reference: "r.png" };

it("a_first_picture_that_differs_is_told_also_when_the_second_does_not", async () => {
  const told = vi.spyOn(console, "warn").mockImplementation(() => {});
  const verdicts: Verdict[] = [MISMATCH, { kind: "match", mismatched: 0 }];
  await expect(settledVerdict("welcome", async () => verdicts.shift() as Verdict, async () => {})).resolves.toEqual({ kind: "match", mismatched: 0 });
  expect(told).toHaveBeenCalledExactlyOnceWith(expect.stringMatching(/^welcome: .*297/));
});

it("a_picture_that_matches_at_once_is_taken_once", async () => {
  const look = vi.fn(async (): Promise<Verdict> => ({ kind: "match", mismatched: 3 }));
  await settledVerdict("welcome", look, async () => {});
  expect(look).toHaveBeenCalledOnce();
});

it("the_page_takes_the_pointer_again_after_a_picture_that_failed", async () => {
  const page = { execute: async (run: () => unknown) => run() } as unknown as WebdriverIO.Browser;
  const pointer = () => document.documentElement.style.getPropertyValue("pointer-events");
  const failed = withoutPointer(page, async () => {
    expect(pointer()).toBe("none");
    throw new Error("no picture");
  });
  await expect(failed).rejects.toThrow("no picture");
  expect(pointer()).toBe("");
});
