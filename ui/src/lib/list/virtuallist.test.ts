import { createRawSnippet, flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import VirtualList from "./VirtualList.svelte";

afterEach(() => {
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

  it("the_row_scrolled_to_stays_in_sight_as_rows_turn_out_higher", async () => {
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
    const [measure, ...others] = watching;
    for (const resized of others) resized([], {} as ResizeObserver);
    flushSync();
    component.scrollToIndex(1000);
    flushSync();
    expect(element.scrollTop).toBe(9810);
    // Each row wraps into three lines.
    vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockReturnValue(30);
    const entries = () => nodes.filter((node) => node.isConnected && node.matches(".item")).map((target) => ({ target }) as ResizeObserverEntry);
    measure(entries(), {} as ResizeObserver);
    await new Promise((resolve) => setTimeout(resolve));
    const bottom = component.offset(1001);
    expect(bottom - element.scrollTop).toBe(200);
    // Scrolled on by hand, a later measurement brings nothing back.
    element.scrollTop -= 500;
    element.dispatchEvent(new Event("scroll"));
    flushSync();
    const at = element.scrollTop;
    vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockReturnValue(31);
    measure(entries(), {} as ResizeObserver);
    await new Promise((resolve) => setTimeout(resolve));
    expect(component.offset(1001) - element.scrollTop).toBeGreaterThan(200);
    expect(Math.abs(element.scrollTop - at)).toBeLessThan(1200);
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
