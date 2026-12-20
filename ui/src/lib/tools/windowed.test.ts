import { describe, expect, it } from "vitest";
import type { ToolChange } from "../api/bindings";
import { ToolLayout, type ToolId } from "./layout.svelte";
import { applyChange, RemoteLayout, ToolWindows, windowsToSync } from "./windowed.svelte";

/** The windows of `layout` with an app that answers only when told, and what it was asked. */
function controlled(layout: ToolLayout) {
  const asked: string[] = [];
  const answers: { resolve: () => void; reject: (reason: unknown) => void }[] = [];
  const failures: string[] = [];
  const ask = (what: string) => {
    asked.push(what);
    return new Promise<void>((resolve, reject) => answers.push({ resolve, reject }));
  };
  const windows = new ToolWindows(layout, {
    open: (id: ToolId) => ask(`open ${id}`),
    close: (id: ToolId) => ask(`close ${id}`),
    failed: (id, error) => failures.push(`${id}: ${String(error)}`),
  });
  return { windows, asked, answers, failures };
}

/** Lets the steps after an answer run. */
const settle = () => new Promise((resolve) => setTimeout(resolve));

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

  it("a_window_that_does_not_start_docks_its_tool_window", async () => {
    const layout = new ToolLayout();
    const { windows, asked, answers, failures } = controlled(layout);
    layout.moveTo("project", "rb");
    layout.setMode("project", "window");
    windows.sync("/p");
    await settle();
    expect(asked).toEqual(["open project"]);
    expect(failures).toEqual([]);
    answers[0].reject("no window");
    await settle();
    expect(layout.tools.project).toEqual({ slot: "rb", mode: "pinned", visible: true });
    expect(failures).toEqual(["project: no window"]);
    // Nothing is left to close, and it can open again.
    windows.sync("/p");
    layout.setMode("project", "window");
    windows.sync("/p");
    await settle();
    expect(asked).toEqual(["open project", "open project"]);
  });

  it("a_window_hidden_while_it_starts_is_closed_and_does_not_dock", async () => {
    const layout = new ToolLayout();
    const { windows, asked, answers, failures } = controlled(layout);
    layout.setMode("project", "window");
    windows.sync("/p");
    await settle();
    layout.hide("project");
    windows.sync("/p");
    await settle();
    expect(asked).toEqual(["open project", "close project"]);
    answers[1].resolve();
    answers[0].reject("gone");
    await settle();
    expect(layout.tools.project.visible).toBe(false);
    expect(failures).toEqual([]);
  });

  it("a_window_opened_by_the_app_only_after_its_closing_is_closed_again", async () => {
    const layout = new ToolLayout();
    const { windows, asked, answers } = controlled(layout);
    layout.setMode("project", "window");
    windows.sync("/p");
    await settle();
    layout.hide("project");
    windows.sync("/p");
    await settle();
    answers[1].resolve();
    answers[0].resolve();
    await settle();
    expect(asked).toEqual(["open project", "close project", "close project"]);
  });

  it("the_window_for_the_next_project_opens_after_the_one_before_closed", async () => {
    const layout = new ToolLayout();
    const { windows, asked, answers } = controlled(layout);
    layout.setMode("project", "window");
    windows.sync("/p");
    await settle();
    answers[0].resolve();
    windows.sync("/q");
    await settle();
    expect(asked).toEqual(["open project", "close project"]);
    answers[1].resolve();
    await settle();
    expect(asked).toEqual(["open project", "close project", "open project"]);
  });

  it("an_old_opening_failure_cannot_dock_the_next_projects_window", async () => {
    const layout = new ToolLayout();
    const { windows, asked, answers, failures } = controlled(layout);
    layout.setMode("project", "window");
    windows.sync("/p");
    await settle();
    windows.sync("/q");
    await settle();
    answers[1].resolve();
    await settle();
    expect(asked).toEqual(["open project", "close project", "open project"]);
    answers[2].resolve();
    await settle();
    answers[0].reject("previous window failed to start");
    await settle();
    expect(layout.tools.project.mode).toBe("window");
    expect(failures).toEqual([]);
  });

  it("an_old_opening_failure_before_the_next_answer_changes_nothing", async () => {
    const layout = new ToolLayout();
    const { windows, asked, answers, failures } = controlled(layout);
    layout.setMode("project", "window");
    windows.sync("/p");
    await settle();
    windows.sync("/q");
    await settle();
    answers[1].resolve();
    await settle();
    answers[0].reject("previous window failed to start");
    await settle();
    expect(layout.tools.project.mode).toBe("window");
    expect(failures).toEqual([]);
    // The answer of the window of /q still counts.
    answers[2].reject("no window");
    await settle();
    expect(layout.tools.project.mode).toBe("pinned");
    expect(failures).toEqual(["project: no window"]);
    expect(asked).toEqual(["open project", "close project", "open project"]);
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
