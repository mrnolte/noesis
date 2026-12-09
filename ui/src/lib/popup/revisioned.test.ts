import { describe, expect, it } from "vitest";
import { RevisionCache } from "./revisioned";

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((yes, no) => {
    resolve = yes;
    reject = no;
  });
  return { resolve, reject, promise };
}

describe("revision cache", () => {
  it("asks_once_for_a_key_while_its_answer_is_coming", async () => {
    const cache = new RevisionCache<string>();
    const answer = deferred<string>();
    let asked = 0;
    const ask = () => (asked++, answer.promise);
    const a = cache.fetch("k", 4, ask);
    const b = cache.fetch("k", 4, ask);
    expect(asked).toBe(1);
    answer.resolve("x");
    expect(await Promise.all([a, b])).toEqual(["x", "x"]);
    expect(cache.get("k", 4)).toBe("x");
    expect(await cache.fetch("k", 4, ask)).toBe("x");
    expect(asked).toBe(1);
  });

  it("an_answer_coming_after_invalidation_is_not_kept", async () => {
    const cache = new RevisionCache<string>();
    const old = deferred<string>();
    const pending = cache.fetch("k", 4, () => old.promise);
    cache.invalidate();
    old.resolve("old");
    // The caller still gets its answer; the cache keeps nothing of it.
    expect(await pending).toBe("old");
    expect(cache.get("k", 4)).toBeUndefined();
    let asked = 0;
    expect(await cache.fetch("k", 4, () => (asked++, Promise.resolve("new")))).toBe("new");
    expect(asked).toBe(1);
  });

  it("a_newer_revision_drops_the_answers_of_older_ones", async () => {
    const cache = new RevisionCache<string>();
    await cache.fetch("k", 4, () => Promise.resolve("four"));
    const late = deferred<string>();
    const old = cache.fetch("j", 4, () => late.promise);
    await cache.fetch("k", 5, () => Promise.resolve("five"));
    expect(cache.get("k", 4)).toBeUndefined();
    expect(cache.get("k", 5)).toBe("five");
    late.resolve("j4");
    await old;
    expect(cache.get("j", 4)).toBeUndefined();
    expect(cache.size).toBe(1);
  });

  it("an_answer_for_an_older_revision_is_given_but_not_kept", async () => {
    const cache = new RevisionCache<string>();
    await cache.fetch("k", 5, () => Promise.resolve("five"));
    expect(await cache.fetch("k", 4, () => Promise.resolve("four"))).toBe("four");
    expect(cache.get("k", 4)).toBeUndefined();
    expect(cache.get("k", 5)).toBe("five");
  });

  it("a_failure_goes_to_the_caller_and_leaves_nothing_behind", async () => {
    const cache = new RevisionCache<string>();
    const failing = deferred<string>();
    const a = cache.fetch("k", 4, () => failing.promise);
    const b = cache.fetch("k", 4, () => failing.promise);
    failing.reject(new Error("gone"));
    await expect(a).rejects.toThrow("gone");
    await expect(b).rejects.toThrow("gone");
    expect(cache.get("k", 4)).toBeUndefined();
    expect(await cache.fetch("k", 4, () => Promise.resolve("again"))).toBe("again");
  });

  it("a_failure_after_invalidation_does_not_free_the_newer_request", async () => {
    const cache = new RevisionCache<string>();
    const old = deferred<string>();
    const first = cache.fetch("k", 4, () => old.promise);
    cache.invalidate();
    const fresh = deferred<string>();
    let asked = 0;
    const second = cache.fetch("k", 4, () => (asked++, fresh.promise));
    old.reject(new Error("old"));
    await expect(first).rejects.toThrow("old");
    // The newer request is still the one coming: a third ask waits for it.
    const third = cache.fetch("k", 4, () => (asked++, fresh.promise));
    fresh.resolve("new");
    expect(await Promise.all([second, third])).toEqual(["new", "new"]);
    expect(asked).toBe(1);
  });
});
