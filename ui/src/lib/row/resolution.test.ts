import { shownAt } from "../fixtures";
import { describe, expect, it } from "vitest";
import { originOf } from "./resolution";

describe("where an ontology comes from", () => {
  it("origin_sentences", () => {
    expect(originOf(null, null, shownAt("/p/o.ttl"))).toEqual({ text: "Project File", catalog: null, file: shownAt("/p/o.ttl"), reason: null });
    expect(originOf({ type: "Catalog", file: shownAt("/p/imports/bfo.owl"), catalog: shownAt("/p/catalog-v001.xml"), line: 4 }, null, shownAt("/p/x.ttl"))).toEqual({
      text: "Resolved via Catalog",
      catalog: shownAt("/p/catalog-v001.xml"),
      file: shownAt("/p/imports/bfo.owl"),
      reason: null,
    });
    const day = 24 * 3600 * 1000;
    expect(originOf({ type: "Web", file: shownAt("/cache/a.owl"), iri: "http://e/a", address: "http://e/a" }, { checked_ms: Date.now() - 3 * day, stale: false }, null).text).toBe("From the Web, Cached 3 Days Ago");
    expect(originOf({ type: "Unresolved", catalog: null }, null, null, "Offline and not in the cache")).toEqual({
      text: "Could Not Be Loaded",
      catalog: null,
      file: null,
      reason: "Offline and not in the cache",
    });
  });
});
