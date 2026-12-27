import { createRawSnippet, flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import VirtualList from "./VirtualList.svelte";

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  document.body.innerHTML = "";
});

/** Frames that run only when asked, at the time asked. */
function clock() {
  let now = 0;
  let id = 0;
  const frames = new Map<number, FrameRequestCallback>();
  vi.spyOn(performance, "now").mockImplementation(() => now);
  vi.stubGlobal("requestAnimationFrame", (f: FrameRequestCallback) => {
    frames.set(++id, f);
    return id;
  });
  vi.stubGlobal("cancelAnimationFrame", (n: number) => frames.delete(n));
  return {
    frames,
    latest: () => id,
    run(n: number, time: number) {
      now = time;
      const f = frames.get(n);
      frames.delete(n);
      f?.(time);
      flushSync();
    },
  };
}

/** A list of 3000 rows 10 px high in a viewport 200 px high. */
function list(items = Array.from({ length: 3000 }, (_, i) => i)) {
  vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(200);
  const component = mount(VirtualList<number>, {
    target: document.body,
    props: {
      items,
      key: String,
      label: "Numbers",
      estimate: () => 10,
      overscan: 0,
      item: createRawSnippet<[number, number]>((value) => ({ render: () => `<span>${value()}</span>` })),
    },
  });
  flushSync();
  return component;
}

describe("virtual list", () => {
  it("an_unmount_ends_a_running_fold_as_cut_short", async () => {
    const time = clock();
    const component = list();
    const fold = component.fold([{ start: 0, count: 900 }], false, 1000);
    const frame = time.latest();
    await unmount(component);
    expect(time.frames.has(frame)).toBe(false);
    expect(await fold).toBeNull();
  });

  /** A list in its measured viewport; `measured` gives the rows in the DOM the height `height`. Its time goes on only
   *  when the test says so: the list holds what it scrolled to for a while. */
  function measuredList() {
    vi.useFakeTimers({ toFake: ["performance", "requestAnimationFrame", "cancelAnimationFrame"] });
    const watching: ResizeObserverCallback[] = [];
    const nodes: Element[] = [];
    vi.stubGlobal("ResizeObserver", class {
      constructor(callback: ResizeObserverCallback) {
        watching.push(callback);
      }
      observe(node: Element) {
        nodes.push(node);
      }
      unobserve() {}
      disconnect() {}
    });
    const component = list();
    const element = component.element()!;
    // Of the viewport and of the rows, in whatever order they were made.
    const resized = (entries: ResizeObserverEntry[]) => watching.forEach((callback) => callback(entries, {} as ResizeObserver));
    resized([]);
    flushSync();
    const measured = async (height: number) => {
      vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockReturnValue(height);
      const entries = nodes.filter((node) => node.isConnected && node.matches(".item")).map((target) => ({ target }) as ResizeObserverEntry);
      resized(entries);
      await new Promise((resolve) => setTimeout(resolve));
      flushSync();
      // Rows a measurement brings into the DOM are observed from the next frame on.
      vi.advanceTimersToNextFrame();
    };
    return { component, element, measured };
  }

  it("a_row_higher_than_the_view_shows_its_start_however_often_it_is_measured", async () => {
    const { component, element, measured } = measuredList();
    component.scrollToIndex(1000);
    flushSync();
    for (const height of [300, 310, 320]) {
      await measured(height);
      expect(component.offset(1001) - component.offset(1000), "measured").toBe(height);
      expect(element.scrollTop - component.offset(1000), `${height} px`).toBe(0);
    }
    component.scrollToIndex(1000);
    expect(element.scrollTop - component.offset(1000), "again").toBe(0);
  });

  it("the_row_scrolled_to_stays_in_sight_as_rows_turn_out_higher", async () => {
    const { component, element, measured } = measuredList();
    component.scrollToIndex(1000);
    flushSync();
    expect(element.scrollTop).toBe(9810);
    // Each row wraps into three lines.
    await measured(30);
    expect(component.offset(1001) - component.offset(1000), "measured").toBe(30);
    const bottom = component.offset(1001);
    expect(bottom - element.scrollTop).toBe(200);
    // Scrolled on by hand, a later measurement brings nothing back.
    element.scrollTop -= 500;
    element.dispatchEvent(new Event("scroll"));
    flushSync();
    const at = element.scrollTop;
    await measured(31);
    expect(component.offset(1001) - element.scrollTop).toBeGreaterThan(200);
    expect(Math.abs(element.scrollTop - at)).toBeLessThan(1200);
  });

  it("after_a_while_the_row_scrolled_to_is_no_longer_held_in_sight", async () => {
    const { component, element, measured } = measuredList();
    component.scrollToIndex(1000);
    flushSync();
    vi.advanceTimersByTime(400);
    await measured(30);
    expect(component.offset(1001) - element.scrollTop, "held").toBe(200);
    // The time counts from the scrolling, not from the last measurement.
    vi.advanceTimersByTime(200);
    await measured(40);
    expect(component.offset(1001) - component.offset(1000), "measured").toBe(40);
    expect(component.offset(1001) - element.scrollTop).toBeGreaterThan(200);
  });

  it("rows_folding_shut_above_the_view_stay_out_of_the_dom", async () => {
    const time = clock();
    const component = list();
    const element = component.element();
    if (!element) throw new Error("no viewport");
    element.scrollTop = 10000;
    element.dispatchEvent(new Event("scroll"));
    flushSync();
    const before = document.querySelectorAll(".item").length;
    const folding = component.fold([{ start: 0, count: 900 }], false, 1000);
    for (const at of [250, 500, 999]) {
      time.run(time.latest(), at);
      // The rows in sight while the part above shuts: as many as before, give or take the edge rows.
      expect(document.querySelectorAll(".item").length).toBeLessThanOrEqual(before + 2);
    }
    time.run(time.latest(), 1001);
    expect(await folding).toBe(false);
    await unmount(component);
  });
});
