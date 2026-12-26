import { shownAt } from "../fixtures";
import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { afterEach, describe, expect, it } from "vitest";
import { Workspace } from "./workspace.svelte";
import { until } from "../../test/helpers";
import { foreign, worded } from "../i18n/i18n.svelte";

afterEach(() => clearMocks());

describe("settings that follow moved files", () => {
  it("moved_file_notification_offers_undo", async () => {
    const calls: [string, unknown][] = [];
    mockWindows("main");
    mockIPC((cmd, args) => {
      calls.push([cmd, args]);
      return null;
    });
    const ws = new Workspace();
    ws.followed({ id: 3, token: 3, moves: [{ from: shownAt("a.ttl"), to: shownAt("sub/a.ttl") }], error: null });
    const [shown] = ws.notifications.list;
    expect(shown.kind).toBe("info");
    expect(worded(shown.text)).toBe("Settings Follow Moved File: a.ttl → sub/a.ttl");
    expect(shown.actions.map((a) => worded(a.label))).toEqual(["Undo"]);
    shown.actions[0].run();
    await until(() => calls.some(([cmd]) => cmd === "undo_followed"));
    expect(calls.find(([cmd]) => cmd === "undo_followed")?.[1]).toEqual({ token: 3 });
    // Not written: a warning that says why, nothing to take back.
    ws.followed({ id: 4, token: null, moves: [{ from: shownAt("b.ttl"), to: shownAt("c.ttl") }], error: foreign("settings.toml is locked") });
    const [failed] = ws.notifications.list;
    expect(failed.kind).toBe("warning");
    expect(worded(failed.text)).toBe("Settings Could Not Follow Moved File: b.ttl → c.ttl (settings.toml is locked)");
    expect(failed.actions).toEqual([]);
  });
});
