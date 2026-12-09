import { afterEach, describe, expect, it, vi } from "vitest";
import { DragState, followPress, startDrag, THRESHOLD, type DropTarget, type Point } from "./drag.svelte";

afterEach(() => {
  document.body.innerHTML = "";
});

function pointer(
  type: string,
  x: number,
  y: number,
  buttons = type === "pointermove" ? 1 : 0,
  { id = 1, ctrlKey = false }: { id?: number; ctrlKey?: boolean } = {},
): PointerEvent {
  // jsdom has no PointerEvent constructor with coordinates everywhere: a MouseEvent with the pointer fields; a move
  // holds the main button unless said otherwise.
  const event = new MouseEvent(type, { clientX: x, clientY: y, screenX: x + 100, screenY: y + 100, bubbles: true, cancelable: true, button: 0, buttons, ctrlKey });
  Object.defineProperty(event, "pointerId", { value: id });
  return event as PointerEvent;
}

function press<T = string>(
  state: DragState,
  find: (p: Point) => DropTarget<T> | null = (p) => ({ value: `${p.x},${p.y}` as T, label: "Here", preview: null }),
  ended?: (dropped: boolean) => void,
) {
  const source = document.createElement("button");
  document.body.append(source);
  const drop = vi.fn();
  const down = pointer("pointerdown", 10, 10);
  Object.defineProperty(down, "currentTarget", { value: source });
  startDrag(down, { title: "Entities", icon: "" }, find, drop, state, ended);
  return { source, drop };
}

describe("drag", () => {
  it("drag_starts_after_threshold", () => {
    const state = new DragState();
    const { drop } = press(state);
    window.dispatchEvent(pointer("pointermove", 10 + THRESHOLD - 1, 10));
    expect(state.active).toBe(false);
    window.dispatchEvent(pointer("pointermove", 30, 40));
    expect(state.active).toBe(true);
    expect(state.item?.title).toBe("Entities");
    expect(state.target?.value).toBe("30,40");
    window.dispatchEvent(pointer("pointerup", 30, 40));
    expect(drop).toHaveBeenCalledOnce();
    expect(drop.mock.calls[0][0].value).toBe("30,40");
    expect(drop.mock.calls[0][1]).toMatchObject({ x: 30, y: 40, screenX: 130, screenY: 140 });
    expect(state.active).toBe(false);
    // The click after the drag does nothing.
    const click = new MouseEvent("click", { bubbles: true, cancelable: true });
    document.body.dispatchEvent(click);
    expect(click.defaultPrevented).toBe(true);
  });

  it("press_without_drag_stays_a_click", () => {
    const state = new DragState();
    const { drop } = press(state);
    window.dispatchEvent(pointer("pointerup", 11, 10));
    expect(drop).not.toHaveBeenCalled();
    const click = new MouseEvent("click", { bubbles: true, cancelable: true });
    document.body.dispatchEvent(click);
    expect(click.defaultPrevented).toBe(false);
  });

  it("a_move_without_the_button_held_ends_a_press_whose_release_was_missed", () => {
    const state = new DragState();
    const { drop } = press(state);
    // The release never came; the pointer moves on with no button held.
    window.dispatchEvent(pointer("pointermove", 50, 50, 0));
    expect(state.active).toBe(false);
    window.dispatchEvent(pointer("pointermove", 80, 80));
    expect(state.active).toBe(false);
    expect(drop).not.toHaveBeenCalled();
  });

  it("escape_cancels_drag", () => {
    const state = new DragState();
    const { drop } = press(state);
    window.dispatchEvent(pointer("pointermove", 50, 50));
    expect(state.active).toBe(true);
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
    expect(state.active).toBe(false);
    window.dispatchEvent(pointer("pointerup", 50, 50));
    expect(drop).not.toHaveBeenCalled();
  });

  it("press_without_drag_does_not_capture_the_pointer", () => {
    // With capture, the click of a press would go to the tab, not to its button: the tab would not switch.
    const capture = vi.fn();
    const old = HTMLElement.prototype.setPointerCapture;
    HTMLElement.prototype.setPointerCapture = capture;
    try {
      const state = new DragState();
      press(state);
      window.dispatchEvent(pointer("pointerup", 11, 10));
      expect(capture).not.toHaveBeenCalled();
      press(state);
      window.dispatchEvent(pointer("pointermove", 40, 40));
      expect(capture).toHaveBeenCalledOnce();
      window.dispatchEvent(pointer("pointerup", 40, 40));
    } finally {
      HTMLElement.prototype.setPointerCapture = old;
    }
  });

  it("end_says_whether_dropped", () => {
    const ended = vi.fn();
    const start = (find: (p: Point) => DropTarget<string> | null) => {
      const source = document.createElement("button");
      document.body.append(source);
      const down = pointer("pointerdown", 10, 10);
      Object.defineProperty(down, "currentTarget", { value: source });
      startDrag(down, { title: "Tab", icon: "" }, find, vi.fn(), new DragState(), ended);
    };
    const here = (): DropTarget<string> => ({ value: "here", label: "", preview: null });
    start(here);
    window.dispatchEvent(pointer("pointermove", 50, 50));
    window.dispatchEvent(pointer("pointerup", 50, 50));
    expect(ended).toHaveBeenLastCalledWith(true);
    // Esc, and released where there is no target: not dropped, the tab glides back.
    start(here);
    window.dispatchEvent(pointer("pointermove", 50, 50));
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
    expect(ended).toHaveBeenLastCalledWith(false);
    start(() => null);
    window.dispatchEvent(pointer("pointermove", 50, 50));
    window.dispatchEvent(pointer("pointerup", 50, 50));
    expect(ended).toHaveBeenLastCalledWith(false);
  });
});

describe("one press", () => {
  it("another_pointer_neither_moves_nor_ends_a_drag", () => {
    const state = new DragState();
    const { drop } = press(state);
    window.dispatchEvent(pointer("pointermove", 50, 10, 1, { id: 2 }));
    expect(state.active).toBe(false);
    window.dispatchEvent(pointer("pointermove", 50, 10));
    expect(state.active).toBe(true);
    window.dispatchEvent(pointer("pointerup", 60, 10, 0, { id: 2 }));
    window.dispatchEvent(pointer("pointercancel", 60, 10, 0, { id: 2 }));
    window.dispatchEvent(pointer("lostpointercapture", 60, 10, 0, { id: 2 }));
    expect(state.active).toBe(true);
    expect(drop).not.toHaveBeenCalled();
    window.dispatchEvent(pointer("pointerup", 70, 10));
    expect(drop).toHaveBeenCalledOnce();
    expect(drop.mock.calls[0][0].value).toBe("70,10");
  });

  it("a_drag_released_where_there_is_no_target_does_not_drop", () => {
    const state = new DragState();
    const ended = vi.fn();
    const { drop } = press(state, (p) => (p.x < 100 ? { value: "inside", label: "Here", preview: null } : null), ended);
    window.dispatchEvent(pointer("pointermove", 50, 10));
    expect(state.target?.value).toBe("inside");
    window.dispatchEvent(pointer("pointerup", 150, 10));
    expect(drop).not.toHaveBeenCalled();
    expect(ended).toHaveBeenCalledExactlyOnceWith(false);
  });

  it("a_drop_takes_the_modifiers_held_at_the_release", () => {
    const state = new DragState();
    const { drop } = press(state, (p) => ({ value: p.copy === true, label: p.copy ? "Add" : "Move", preview: null }));
    window.dispatchEvent(pointer("pointermove", 50, 10));
    window.dispatchEvent(pointer("pointerup", 50, 10, 0, { ctrlKey: true }));
    expect(drop.mock.calls[0][0].value).toBe(true);
    expect(drop.mock.calls[0][1].copy).toBe(true);
  });

  it("a_drag_outlives_its_source_leaving_the_page", () => {
    const state = new DragState();
    const ended = vi.fn();
    const { source, drop } = press(state, undefined, ended);
    window.dispatchEvent(pointer("pointermove", 50, 10));
    // A dragged row the list unmounts while it scrolls: the capture goes with it, the drag goes on.
    source.remove();
    window.dispatchEvent(pointer("lostpointercapture", 50, 10));
    window.dispatchEvent(pointer("pointermove", 60, 10));
    expect(state.active).toBe(true);
    window.dispatchEvent(pointer("pointerup", 60, 10));
    expect(drop).toHaveBeenCalledOnce();
    expect(ended).toHaveBeenCalledExactlyOnceWith(true);
  });

  it("a_release_where_the_last_move_was_does_not_ask_again", () => {
    const state = new DragState();
    const find = vi.fn((p: Point): DropTarget<string> => ({ value: `${p.x}`, label: "Here", preview: null }));
    const { drop } = press(state, find);
    window.dispatchEvent(pointer("pointermove", 50, 10));
    window.dispatchEvent(pointer("pointerup", 50, 10));
    expect(find).toHaveBeenCalledOnce();
    expect(drop.mock.calls[0][0].value).toBe("50");
  });

  it("a_target_that_fails_at_the_release_still_ends_the_drag", () => {
    const state = new DragState();
    const ended = vi.fn();
    const { drop } = press(state, (p) => {
      if (p.x > 100) throw new Error("gone");
      return { value: "here", label: "Here", preview: null };
    }, ended);
    window.dispatchEvent(pointer("pointermove", 50, 10));
    // The error is not swallowed: it reaches the page as any error of a listener.
    const errors: string[] = [];
    const heard = (e: ErrorEvent) => {
      errors.push(e.message);
      e.preventDefault();
    };
    window.addEventListener("error", heard);
    window.dispatchEvent(pointer("pointerup", 150, 10));
    window.removeEventListener("error", heard);
    expect(errors).toEqual(["gone"]);
    expect(state.active).toBe(false);
    expect(ended).toHaveBeenCalledExactlyOnceWith(false);
    expect(drop).not.toHaveBeenCalled();
  });

  it("a_followed_press_ends_a_drag_under_way", () => {
    const state = new DragState();
    const ended = vi.fn();
    const { drop } = press(state, undefined, ended);
    window.dispatchEvent(pointer("pointermove", 50, 10));
    const grip = document.createElement("div");
    document.body.append(grip);
    grip.addEventListener("pointerdown", (e) => followPress(e as PointerEvent, () => {}));
    grip.dispatchEvent(pointer("pointerdown", 10, 10));
    expect(state.active).toBe(false);
    expect(ended).toHaveBeenCalledExactlyOnceWith(false);
    window.dispatchEvent(pointer("pointerup", 50, 10));
    expect(drop).not.toHaveBeenCalled();
  });
});

describe("following a press", () => {
  it("a_followed_press_ends_with_a_move_without_the_button_held", () => {
    const grip = document.createElement("div");
    document.body.append(grip);
    const moves: number[] = [];
    let ended = 0;
    grip.addEventListener("pointerdown", (e) => followPress(e as PointerEvent, (m) => moves.push(m.clientX), () => ended++));
    grip.dispatchEvent(pointer("pointerdown", 10, 10));
    grip.dispatchEvent(pointer("pointermove", 20, 10));
    // The release was missed: the next move has no button held.
    grip.dispatchEvent(pointer("pointermove", 30, 10, 0));
    grip.dispatchEvent(pointer("pointermove", 40, 10));
    expect(moves).toEqual([20]);
    expect(ended).toBe(1);
    grip.remove();
  });

  it("a_followed_press_ends_once_with_its_release", () => {
    const grip = document.createElement("div");
    document.body.append(grip);
    let ended = 0;
    grip.addEventListener("pointerdown", (e) => followPress(e as PointerEvent, () => {}, () => ended++));
    grip.dispatchEvent(pointer("pointerdown", 10, 10));
    grip.dispatchEvent(pointer("pointerup", 10, 10));
    grip.dispatchEvent(pointer("lostpointercapture", 10, 10));
    expect(ended).toBe(1);
    grip.remove();
  });

  it("a_followed_press_ends_when_cancelled_or_its_capture_is_lost", () => {
    const grip = document.createElement("div");
    document.body.append(grip);
    let ended = 0;
    grip.addEventListener("pointerdown", (e) => followPress(e as PointerEvent, () => {}, () => ended++));
    grip.dispatchEvent(pointer("pointerdown", 10, 10));
    grip.dispatchEvent(pointer("pointercancel", 10, 10));
    grip.dispatchEvent(pointer("pointerdown", 10, 10));
    grip.dispatchEvent(pointer("lostpointercapture", 10, 10));
    expect(ended).toBe(2);
    grip.remove();
  });

  it("a_followed_press_ends_once_its_element_left_the_page", () => {
    const grip = document.createElement("div");
    document.body.append(grip);
    const moves: number[] = [];
    let ended = 0;
    grip.addEventListener("pointerdown", (e) => followPress(e as PointerEvent, (m) => moves.push(m.clientX), () => ended++));
    grip.dispatchEvent(pointer("pointerdown", 10, 10));
    // Unmounted mid-press: its moves now come from elsewhere on the page.
    grip.remove();
    window.dispatchEvent(pointer("pointermove", 20, 10));
    window.dispatchEvent(pointer("pointermove", 30, 10));
    expect(moves).toEqual([]);
    expect(ended).toBe(1);
  });

  it("a_second_press_ends_the_first", () => {
    const one = document.createElement("div");
    const two = document.createElement("div");
    document.body.append(one, two);
    const moves: string[] = [];
    const ended: string[] = [];
    one.addEventListener("pointerdown", (e) => followPress(e as PointerEvent, () => moves.push("one"), () => ended.push("one")));
    two.addEventListener("pointerdown", (e) => followPress(e as PointerEvent, () => moves.push("two"), () => ended.push("two")));
    one.dispatchEvent(pointer("pointerdown", 10, 10));
    two.dispatchEvent(pointer("pointerdown", 10, 10));
    expect(ended).toEqual(["one"]);
    two.dispatchEvent(pointer("pointermove", 20, 10));
    expect(moves).toEqual(["two"]);
    two.dispatchEvent(pointer("pointerup", 20, 10));
    expect(ended).toEqual(["one", "two"]);
    one.remove();
    two.remove();
  });
});
