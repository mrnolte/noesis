import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, describe, expect, it } from "vitest";
import type { RecentProject } from "../api/bindings";
import { recentEntries } from "./menu";
import { avatarColor, currentRecent, firstOpenable, initials, matching, projectName, relativeTime } from "./recent";

function recent(path: string, missing = false): RecentProject {
  return { path, name: path.split("/").pop() ?? path, folder: true, opened_ms: 0, missing };
}

afterEach(() => clearMocks());

describe("recent projects", () => {
  it("names a project after its folder or file", () => {
    expect(projectName("/work/acme-mfg")).toBe("acme-mfg");
    expect(projectName("C:\\Work\\pizza.owl")).toBe("pizza.owl");
    expect(projectName("/work/go/")).toBe("go");
  });

  it("gives initials and a stable color", () => {
    expect(initials("acme-mfg")).toBe("AM");
    expect(initials("pizza.owl")).toBe("PI");
    expect(initials("GeneOntology")).toBe("GO");
    expect(initials("x")).toBe("X");
    expect(avatarColor("acme-mfg")).toBe(avatarColor("acme-mfg"));
  });

  it("welcome_search_matches_name_and_path", () => {
    const list = [recent("/work/acme-mfg"), recent("/data/pizza.owl"), recent("/work/go", true)];
    expect(matching(list, "").map((p) => projectName(p.path))).toEqual(["acme-mfg", "pizza.owl", "go"]);
    expect(matching(list, "PIZ").map((p) => projectName(p.path))).toEqual(["pizza.owl"]);
    expect(matching(list, "work").map((p) => projectName(p.path))).toEqual(["acme-mfg", "go"]);
  });

  it("a_project_is_found_by_its_shown_name_as_well", () => {
    const renamed = { ...recent("/work/a"), name: "Renamed Project" };
    const other = recent("/work/b");
    expect(matching([renamed, other], "renamed")).toEqual([renamed]);
    expect(matching([renamed, other], "PROJECT")).toEqual([renamed]);
    expect(matching([renamed, other], "work/a")).toEqual([renamed]);
    expect(matching([renamed, other], "  ")).toEqual([renamed, other]);
    expect(matching([], "renamed")).toEqual([]);
  });

  it("enter_opens_the_first_openable_match", () => {
    const list = [recent("/work/go", true), recent("/work/acme-mfg")];
    expect(firstOpenable(matching(list, "work"))?.path).toBe("/work/acme-mfg");
    expect(firstOpenable(matching(list, "go"))).toBeNull();
  });

  it("says when it was opened", () => {
    const now = Date.UTC(2026, 9, 27, 12);
    expect(relativeTime(now - 30_000, now)).toBe("Just Now");
    expect(relativeTime(now - 5 * 60_000, now)).toBe("5 Minutes Ago");
    expect(relativeTime(now - 60 * 60_000, now)).toBe("1 Hour Ago");
    expect(relativeTime(now - 26 * 3_600_000, now)).toBe("Yesterday");
    expect(relativeTime(now - 3 * 86_400_000, now)).toBe("3 Days Ago");
    expect(relativeTime(Date.UTC(2026, 0, 5), now)).toBe(new Date(Date.UTC(2026, 0, 5)).toLocaleDateString());
  });

  it("checks the project of the window however its path is spelt", async () => {
    // The shell compares the places; here a folder that differs in case and separators only.
    mockIPC((cmd, args) => {
      if (cmd !== "same_places") return null;
      const { place, paths } = args as { place: string; paths: string[] };
      const key = (p: string) => p.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
      return paths.map((p) => key(p) === key(place));
    });
    const list = [recent("/work/go"), recent("c:/work/pizza")];
    const current = await currentRecent("C:\\Work\\Pizza\\", list);
    expect(current).toBe("c:/work/pizza");
    const entries = recentEntries(list, current, () => {}, () => {});
    const checked = entries.map((e) => (e.kind === "item" ? e.checked : null));
    expect(checked).toEqual(["", "✓"]);
    expect(await currentRecent(null, list)).toBeNull();
  });
});
