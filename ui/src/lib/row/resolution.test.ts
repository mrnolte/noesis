import { describe, expect, it } from "vitest";
import { originOf } from "./resolution";

describe("where an ontology comes from", () => {
  it("origin_sentences", () => {
    expect(originOf(null, null, "/p/o.ttl")).toEqual({ text: "Project File", catalog: null, file: "/p/o.ttl", reason: null });
    expect(originOf({ type: "Catalog", file: "/p/imports/bfo.owl", catalog: "/p/catalog-v001.xml", line: 4 }, null, "x")).toEqual({
      text: "Resolved via Catalog",
      catalog: "/p/catalog-v001.xml",
      file: "/p/imports/bfo.owl",
      reason: null,
    });
    const day = 24 * 3600 * 1000;
    expect(originOf({ type: "Web", file: "/cache/a.owl", iri: "http://e/a" }, Date.now() - 3 * day, null).text).toBe("From the Web, Cached 3 Days Ago");
    expect(originOf({ type: "Unresolved", catalog: null }, null, null, "Offline and not in the cache")).toEqual({
      text: "Could Not Be Loaded",
      catalog: null,
      file: null,
      reason: "Offline and not in the cache",
    });
  });
});
