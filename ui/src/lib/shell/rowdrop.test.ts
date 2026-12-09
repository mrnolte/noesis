// Rows dropped on the editors open where they were released: the first at the place, the others after it in the
// same group, also those already open in another group.

import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { flushSync, tick } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import { dragging } from "../drag/drag.svelte";
import EditorArea from "./EditorArea.svelte";
import { dragToEditor } from "./rowdrag";
import { Workspace } from "./workspace.svelte";
import { cleanUp, mountTest } from "../../test/helpers";

if (typeof Element.prototype.getAnimations !== "function") Element.prototype.getAnimations = () => [];

let ws: Workspace | null = null;
afterEach(() =>
  cleanUp({
    afterUnmount: () => {
      dragging.item = null;
      dragging.target = null;
      ws?.stop();
      ws = null;
    },
  }),
);

function pointer(type: string, x: number, y: number) {
  const event = new MouseEvent(type, { button: 0, buttons: type === "pointerup" ? 0 : 1, bubbles: true, cancelable: true, clientX: x, clientY: y, screenX: x, screenY: y });
  Object.defineProperty(event, "pointerId", { value: 1 });
  return event;
}

/** Tabs a and b, b split off to the right: a in g1, b in g2. */
function split(): Workspace {
  mockIPC(() => null, { shouldMockEvents: true });
  mockWindows("main");
  const w = new Workspace();
  ws = w;
  w.openTab({ type: "entity", iri: "http://e/a" }, "a", "Class");
  w.openTab({ type: "entity", iri: "http://e/b" }, "b", "Class");
  w.editors.split("iri:http://e/b", "g1", "right");
  mountTest(EditorArea, { target: document.body, props: { ws: w } });
  flushSync();
  return w;
}

const row = (name: string) => ({ target: { type: "entity" as const, iri: `http://e/${name}` }, title: name, kind: "Class" as const });

describe("rows dropped on the editors", () => {
  it("all_dragged_rows_open_in_the_group_they_were_dropped_on", async () => {
    const w = split();
    w.editorDrop!.find = () => ({ value: { type: "move", group: "g2", index: 1 }, label: "Open Here", preview: null });
    const source = document.createElement("div");
    document.body.append(source);
    source.addEventListener("pointerdown", (event) => dragToEditor(event as PointerEvent, w, row("c"), [row("a"), row("d")]));
    source.dispatchEvent(pointer("pointerdown", 0, 0));
    window.dispatchEvent(pointer("pointermove", 20, 20));
    window.dispatchEvent(pointer("pointerup", 20, 20));
    await tick();
    // a is open in g1 as well; here it opens in g2, after c, and d after it.
    expect(w.editors.group("g2")?.tabs).toEqual(["iri:http://e/b", "iri:http://e/c", expect.any(String), "iri:http://e/d"]);
    expect(w.tab(w.editors.group("g2")!.tabs[2])?.key).toBe("iri:http://e/a");
    expect(w.editors.group("g1")?.tabs).toEqual(["iri:http://e/a"]);
    expect(w.editors.focused).toBe("g2");
  });

  it("rows_dropped_beside_a_group_open_together_in_the_new_split", () => {
    const w = split();
    w.editorDrop!.drop({ type: "split", group: "g1", side: "bottom" }, [row("c"), row("d")]);
    const at = w.editors.position("iri:http://e/c")!;
    expect(at.group).not.toBe("g1");
    expect(w.editors.group(at.group)?.tabs).toEqual(["iri:http://e/c", "iri:http://e/d"]);
  });
});
