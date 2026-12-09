import { describe, expect, it } from "vitest";
import type { ToolChange } from "../api/bindings";
import { ToolLayout } from "./layout.svelte";
import { applyChange, RemoteLayout, windowsToSync } from "./windowed.svelte";

describe("tool windows in windows of their own", () => {
  it("window_mode_opens_and_closes_windows", () => {
    const layout = new ToolLayout();
    const open = new Set<"entities" | "project">();
    expect(windowsToSync(layout, open)).toEqual({ opening: [], closing: [] });
    layout.setMode("project", "window");
    expect(windowsToSync(layout, open)).toEqual({ opening: ["project"], closing: [] });
    open.add("project");
    // Hidden from the stripe or docked again: the window closes.
    layout.hide("project");
    expect(windowsToSync(layout, open)).toEqual({ opening: [], closing: ["project"] });
    layout.show("project");
    layout.moveTo("project", "rb");
    expect(windowsToSync(layout, open)).toEqual({ opening: [], closing: ["project"] });
  });

  it("window_menu_changes_the_owner_layout", () => {
    const sent: ToolChange[] = [];
    const remote = new RemoteLayout("entities", "lb", (change) => sent.push(change));
    expect(remote.tools.entities).toEqual({ slot: "lb", mode: "window", visible: true });
    remote.setMode("entities", "float");
    remote.setMode("entities", "window");
    remote.moveTo("entities", "br");
    remote.hide();
    remote.focusLeft();
    expect(sent).toEqual([{ type: "Mode", mode: "float" }, { type: "Slot", slot: "br" }, { type: "Hide" }]);
    // The project window applies them.
    const layout = new ToolLayout();
    layout.setMode("entities", "window");
    applyChange(layout, "entities", sent[0]);
    expect(layout.tools.entities.mode).toBe("float");
    applyChange(layout, "entities", sent[1]);
    expect(layout.tools.entities).toEqual({ slot: "br", mode: "pinned", visible: true });
    applyChange(layout, "entities", sent[2]);
    expect(layout.tools.entities.visible).toBe(false);
    applyChange(layout, "problems", { type: "Hide" });
    applyChange(layout, "entities", { type: "Mode", mode: "sideways" });
    expect(layout.tools.entities.mode).toBe("pinned");
  });

  it("closing_its_window_docks_the_tool_window", () => {
    const layout = new ToolLayout();
    layout.moveTo("project", "rb");
    layout.setMode("project", "window");
    const open = new Set<"entities" | "project">(["project"]);
    // × of the window: the app sends Dock, the tool window is back in its slot, pinned and shown.
    applyChange(layout, "project", { type: "Dock" });
    expect(layout.tools.project).toEqual({ slot: "rb", mode: "pinned", visible: true });
    expect(layout.docked("rb")).toBe("project");
    expect(windowsToSync(layout, open)).toEqual({ opening: [], closing: ["project"] });
  });
});
