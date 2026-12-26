import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { afterEach, describe, expect, it } from "vitest";
import { ValueTypesCache } from "./context";
import { foreign } from "../i18n/i18n.svelte";

afterEach(() => clearMocks());

/** The core: the value types of a document at the revision `now` says; counts the questions. */
function core(now: { revision: number; fail?: boolean }) {
  const asked = { n: 0 };
  mockIPC((cmd) => {
    if (cmd !== "value_types") return null;
    asked.n++;
    if (now.fail) throw { code: "Io", message: foreign("gone"), rejection: null, field: null, unsaved: null };
    return { revision: now.revision, languages: [`x-${now.revision}`], datatypes: [] };
  });
  mockWindows("main");
  return asked;
}

describe("value types of documents", () => {
  it("only_the_newest_revision_of_a_document_is_kept", async () => {
    const now = { revision: 1 };
    const asked = core(now);
    const cache = new ValueTypesCache();
    for (now.revision = 1; now.revision <= 16; now.revision++) await cache.get(3, now.revision);
    expect(asked.n).toBe(16);
    expect(cache.size).toBe(1);
    // An older view takes the newer types: no question for a revision gone by.
    expect((await cache.get(3, 2))?.languages).toEqual(["x-16"]);
    expect(asked.n).toBe(16);
  });

  it("one_question_for_a_revision_however_often_asked", async () => {
    const asked = core({ revision: 5 });
    const cache = new ValueTypesCache();
    await Promise.all([cache.get(3, 5), cache.get(3, 5), cache.get(3, 5)]);
    expect(asked.n).toBe(1);
  });

  it("an_answer_that_failed_is_asked_for_again", async () => {
    const now = { revision: 5, fail: true };
    const asked = core(now);
    const cache = new ValueTypesCache();
    expect(await cache.get(3, 5)).toBeNull();
    now.fail = false;
    expect((await cache.get(3, 5))?.languages).toEqual(["x-5"]);
    expect(asked.n).toBe(2);
  });

  it("each_project_has_its_own", async () => {
    const asked = core({ revision: 5 });
    await new ValueTypesCache().get(3, 5);
    await new ValueTypesCache().get(3, 5);
    expect(asked.n).toBe(2);
  });
});
