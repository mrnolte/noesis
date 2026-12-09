import { describe, expect, it } from "vitest";
import { HeightIndex, reindex } from "./heights";

describe("HeightIndex", () => {
  it("offsets_are_prefix_sums_and_find_inverts_them", () => {
    const heights = Array.from({ length: 10_000 }, (_, i) => 20 + (i % 7));
    const index = new HeightIndex(heights);
    let sum = 0;
    for (let i = 0; i < heights.length; i += 997) {
      sum = heights.slice(0, i).reduce((a, b) => a + b, 0);
      expect(index.offset(i)).toBe(sum);
      expect(index.find(sum)).toBe(i);
      expect(index.find(sum + heights[i] - 1)).toBe(i);
    }
    expect(index.total()).toBe(heights.reduce((a, b) => a + b, 0));
  });

  it("height_index_splice_matches_rebuild", () => {
    // A small deterministic generator, so a failure repeats.
    let seed = 7;
    const random = (n: number) => {
      seed = (seed * 1103515245 + 12345) % 2147483648;
      return seed % n;
    };
    let heights = Array.from({ length: 300 }, () => 10 + random(40));
    let index = new HeightIndex(heights);
    for (let round = 0; round < 200; round++) {
      const start = random(heights.length + 3);
      const deleteCount = random(30);
      const inserted = Array.from({ length: random(30) }, () => 10 + random(40));
      heights = [...heights];
      heights.splice(start, deleteCount, ...inserted);
      index = index.splice(start, deleteCount, inserted);
      const rebuilt = new HeightIndex(heights);
      expect(index.length).toBe(rebuilt.length);
      expect(index.total()).toBe(rebuilt.total());
      for (let i = 0; i <= heights.length; i += 1 + random(17)) {
        expect(index.offset(i)).toBe(rebuilt.offset(i));
        expect(index.height(i)).toBe(rebuilt.height(i));
        expect(index.find(rebuilt.offset(i))).toBe(rebuilt.find(rebuilt.offset(i)));
      }
      // The new index works on its own: setting a height moves what is below.
      if (heights.length > 0) {
        const at = random(heights.length);
        index.set(at, heights[at] + 5);
        rebuilt.set(at, heights[at] + 5);
        heights[at] += 5;
        expect(index.total()).toBe(rebuilt.total());
      }
    }
  });

  it("patch_keeps_measured_heights_outside_changed_range", () => {
    const keys = (from: number, to: number) => Array.from({ length: to - from }, (_, i) => `r${from + i}`);
    const before = keys(0, 1000);
    let index = new HeightIndex(before.map(() => 27));
    // Measured: some rows above and below the patch are taller than estimated.
    index.set(3, 60);
    index.set(990, 45);
    // A patch replaces rows 500 to 549 by 50 new rows.
    const next = [...keys(0, 500), ...keys(5000, 5050), ...keys(550, 1000)];
    const asked: string[] = [];
    index = reindex(index, before, next, (k) => k, (k) => {
      asked.push(k);
      return 30;
    });
    expect(asked).toEqual(keys(5000, 5050));
    expect(index.length).toBe(1000);
    expect(index.height(3)).toBe(60);
    expect(index.height(990)).toBe(45);
    expect(index.height(500)).toBe(30);
    expect(index.total()).toBe(948 * 27 + 60 + 45 + 50 * 30);
    // Folding inserts and removes items in the same way; an empty list and an unchanged list work too.
    expect(reindex(index, next, [], (k) => k, () => 1).length).toBe(0);
    expect(reindex(index, next, [...next], (k) => k, () => 1).total()).toBe(index.total());
  });

  it("splice leaves the old index as it was", () => {
    const old = new HeightIndex([10, 20, 30]);
    const next = old.splice(1, 1, [5, 5]);
    expect([old.length, old.total()]).toEqual([3, 60]);
    expect([next.length, next.total(), next.offset(3)]).toEqual([4, 50, 20]);
  });

  it("measured heights move everything below", () => {
    const index = new HeightIndex([10, 10, 10, 10]);
    expect(index.set(1, 30)).toBe(true);
    expect(index.set(1, 30)).toBe(false);
    expect(index.offset(2)).toBe(40);
    expect(index.find(39)).toBe(1);
    expect(index.find(40)).toBe(2);
    expect(index.find(10_000)).toBe(3);
    expect(new HeightIndex([]).find(5)).toBe(0);
  });
});
