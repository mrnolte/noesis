<!--
  Virtualizes items using estimated heights, ResizeObserver measurements and a HeightIndex. Keys must be unique;
  replacing the item array preserves measured heights by key and anchors the visible row during measurement.
  `pad` reserves space above the content; its caller adjusts scrolling when it changes. `width` enables horizontal
  scrolling. Folding clips rows and shifts later rows; regions taller than the viewport animate only that height,
  revealing the remainder at completion. A replacement item array ends the fold. `overlay` shares content coordinates
  below `pad`; `tail` reserves space after the items.
-->
<script lang="ts" generics="T">
  import { onDestroy, onMount, tick, untrack, type Snippet } from "svelte";
  import { overlayScroll } from "../scroll/overlay";
  import { holdFocus } from "./focus";
  import { HeightIndex, reindex } from "./heights";

  let {
    items,
    key,
    estimate,
    item,
    overscan = 400,
    label,
    role = "list",
    onscrolled,
    onindexed,
    onrange,
    pad = 0,
    tail = 0,
    width = 0,
    overlay,
    keep = null,
    active,
    onkeydown,
    marks = [],
    onmark,
  }: {
    /** Marks along the scroll bar: where the problems are. */
    marks?: import("../scroll/overlay").RailMark[];
    onmark?: (key: string) => void;
    /** For a tree that has the focus itself, not its rows: the id of the element of the row the keys are at, `null` for
     *  none. That row has to stay in the DOM (`keep`). */
    active?: string | null;
    onkeydown?: (event: KeyboardEvent) => void;
    /** The key of an item that stays in the DOM where it is, however far it is scrolled away: the user types in it, or
     *  it is what `active` names. */
    keep?: string | null;
    items: T[];
    key: (item: T) => string;
    estimate: (item: T) => number;
    item: Snippet<[T, number]>;
    overscan?: number;
    label: string;
    /** `list` with list items, or `tree` whose items hold their own tree items (`treeItem`). */
    role?: "list" | "tree";
    onscrolled?: (top: number) => void;
    /** Called with the time the height index took for a new item list (ms), for a measurement. */
    onindexed?: (ms: number) => void;
    /** Called with the items in the DOM (in and near the viewport) whenever they change: placeholders in it load. */
    onrange?: (start: number, end: number) => void;
    /** Room above the items, in px. */
    pad?: number;
    /** Room below the items, in px: the list scrolls past their end. */
    tail?: number;
    /** What lies over the items in the content (the bars of tables). */
    overlay?: Snippet;
    /** The least width of the items, in px: wider than the list, the list scrolls sideways as a whole; 0 for none. */
    width?: number;
  } = $props();

  let viewport: HTMLDivElement | undefined = $state();
  let scrollTop = $state(0);
  let height = $state(0);
  // Measured heights by key, kept across new item lists (patches keep unchanged rows and their heights).
  const measured = new Map<string, number>();
  // The height index and the items it is for; measured heights are set in it in place, `version` tells.
  let heights = new HeightIndex([]);
  let indexed: T[] = [];
  let version = $state(0);

  /** The index for `next`: items with the same keys at the start and the end keep their heights by position. */
  function sync(next: T[]): HeightIndex {
    if (next === indexed) return heights;
    const started = performance.now();
    heights = reindex(heights, indexed, next, key, (it) => measured.get(key(it)) ?? estimate(it));
    indexed = next;
    onindexed?.(performance.now() - started);
    return heights;
  }

  // A new object on every change, so what depends on the index runs again after a height was set in place.
  const current = $derived.by(() => {
    void version;
    return { index: sync(items) };
  });

  const viewHeight = $derived(height > 0 ? height : typeof window === "undefined" ? 800 : window.innerHeight);

  /** A part of the list that glides open or shut: its items, their whole height and the height it glides over. */
  interface Region {
    start: number;
    count: number;
    full: number;
    span: number;
  }
  // The parts folding now, how far they are open (0 to 1), and the items they belong to.
  let regions = $state.raw<Region[]>([]);
  let opened = $state(1);
  let regionItems: T[] | null = null;
  let running: { frame: number; open: boolean; done: ((open: boolean | null) => void)[] } | null = null;

  /** How much of `r` shows: all of it once open, else the part of its span reached. */
  function revealed(r: Region): number {
    return opened >= 1 ? r.full : opened * r.span;
  }

  /** The place in the list of what shows at `y` while parts fold: below a folding part, what is cut off of it is
   *  added, as the rows there are moved up by it. */
  function unfolded(y: number): number {
    const index = current.index;
    let shift = 0;
    for (const r of regions) {
      const from = index.offset(r.start) - shift;
      if (y < from) break;
      if (y < from + revealed(r)) return y + shift;
      shift += r.full - revealed(r);
    }
    return y + shift;
  }

  /** The first item of `r` that its fold cuts off entirely; its end if none. */
  function firstCut(r: Region): number {
    const index = current.index;
    const edge = index.offset(r.start) + revealed(r);
    let at = index.find(edge);
    if (index.offset(at) < edge) at++;
    return Math.min(r.start + r.count, Math.max(r.start, at));
  }

  /** The folding part that holds item `i` and cuts it off entirely, if any. */
  function cutOff(i: number): Region | undefined {
    return regions.find((r) => i >= r.start && i < r.start + r.count && i >= firstCut(r));
  }

  /** The height of the items of `r` left out of the DOM (cut off entirely, in the range shown): the rows below
   *  take their place already. */
  function skipped(r: Region): number {
    const index = current.index;
    const from = Math.max(firstCut(r), range.start);
    const to = Math.min(r.start + r.count, range.end);
    return to > from ? index.offset(to) - index.offset(from) : 0;
  }

  /** Where item `i` moves while parts fold, and how much of its bottom is cut off. */
  function look(i: number): { y: number; cut: number } {
    let y = 0;
    for (const r of regions) {
      if (i < r.start) break;
      if (i >= r.start + r.count) {
        y -= r.full - revealed(r) - skipped(r);
        continue;
      }
      const index = current.index;
      const h = index.height(i);
      const shown = Math.max(0, Math.min(h, revealed(r) - (index.offset(i) - index.offset(r.start))));
      return { y, cut: h - shown };
    }
    return { y, cut: 0 };
  }

  const range = $derived.by(() => {
    const index = current.index;
    if (items.length === 0) return { start: 0, end: 0 };
    // Rows moved up by folding parts come into view from further down, at both edges.
    const at = (y: number) => index.find(regions.length > 0 ? unfolded(y) : y);
    const start = at(Math.max(0, scrollTop - pad - overscan));
    const end = Math.min(items.length, at(Math.max(0, scrollTop - pad + viewHeight + overscan)) + 1);
    return { start, end };
  });
  // Rows a folding part cuts off entirely stay out of the DOM: a part of 40 000 rows that shuts would put them all
  // in otherwise.
  const shown = $derived.by(() => {
    if (regions.length === 0) return items.slice(range.start, range.end).map((it, i) => ({ it, i: range.start + i }));
    const out: { it: T; i: number }[] = [];
    let i = range.start;
    while (i < range.end) {
      const r = cutOff(i);
      if (r) {
        i = r.start + r.count;
        continue;
      }
      out.push({ it: items[i], i });
      i++;
    }
    return out;
  });
  const keptAt = $derived(keep === null ? -1 : items.findIndex((it) => key(it) === keep));
  // In the order of the list, so that the item kept is not moved in the DOM, where it would lose the focus.
  const visible = $derived.by(() => {
    if (keptAt < 0 || (keptAt >= range.start && keptAt < range.end)) return shown;
    const kept = { it: items[keptAt], i: keptAt };
    return keptAt < range.start ? [kept, ...shown] : [...shown, kept];
  });
  const top = $derived(current.index.offset(range.start));

  $effect(() => {
    const { start, end } = range;
    untrack(() => onrange?.(start, end));
  });
  const total = $derived(current.index.total());

  let observer: ResizeObserver | null = null;
  const observed = new Map<Element, string>();

  /** A measurement moved the items in this frame. Items it brought into the DOM are observed from the next frame on,
   *  which measures them then; observed in this one, their first size could not be delivered any more and the
   *  browser would report a ResizeObserver loop. */
  let settling = false;

  function observe(node: HTMLElement, k: string) {
    observed.set(node, k);
    if (settling) {
      requestAnimationFrame(() => {
        if (observed.has(node)) observer?.observe(node);
      });
    } else {
      observer?.observe(node);
    }
    return {
      update(next: string) {
        observed.set(node, next);
      },
      destroy() {
        observed.delete(node);
        observer?.unobserve(node);
      },
    };
  }

  /** The position of the item with key `k`: first where it was, then in all items. */
  function position(k: string, near: number): number {
    if (indexed[near] !== undefined && key(indexed[near]) === k) return near;
    return indexed.findIndex((it) => key(it) === k);
  }

  function measure(entries: ResizeObserverEntry[]) {
    let changed = false;
    const index = sync(items);
    // Keep the first visible item where it is while heights above it change.
    const anchor = index.find(Math.max(0, scrollTop - pad));
    const anchorKey = items[anchor] === undefined ? null : key(items[anchor]);
    const delta = scrollTop - pad - index.offset(anchor);
    for (const entry of entries) {
      const k = observed.get(entry.target);
      if (k === undefined) continue;
      const h = (entry.target as HTMLElement).offsetHeight;
      if (h > 0 && measured.get(k) !== h) {
        measured.set(k, h);
        const at = position(k, Number((entry.target as HTMLElement).dataset.index));
        if (at >= 0) index.set(at, h);
        changed = true;
      }
    }
    if (!changed) return;
    if (!settling) {
      settling = true;
      requestAnimationFrame(() => (settling = false));
    }
    version++;
    void tick().then(() => {
      if (viewport && anchorKey !== null) {
        const index = sync(items);
        const at = position(anchorKey, anchor);
        if (at >= 0) {
          const next = pad + index.offset(at) + delta;
          if (Math.abs(next - viewport.scrollTop) > 0.5) viewport.scrollTop = next;
        }
      }
      if (aim !== null && performance.now() < aim.until) {
        const { of, align, until } = aim;
        scrollToIndex(items.findIndex((it) => key(it) === of), align);
        if (aim !== null) aim.until = until;
      }
    });
  }

  onMount(() => {
    if (typeof ResizeObserver !== "undefined") {
      observer = new ResizeObserver(measure);
      for (const node of observed.keys()) observer.observe(node);
      const size = new ResizeObserver(() => {
        if (viewport) height = viewport.clientHeight;
      });
      if (viewport) size.observe(viewport);
      return () => {
        observer?.disconnect();
        size.disconnect();
      };
    }
    if (viewport) height = viewport.clientHeight;
  });

  /** How long after `scrollToIndex` its item is kept in sight, in ms: long enough for the rows there to be measured. */
  const AIM_MS = 500;
  /** The item scrolled to last: the rows come into the DOM with it, and those that turn out higher than estimated would
   *  push it out of sight. It ends when the list is scrolled on. */
  let aim: { of: string; align: "start" | "nearest"; at: number; until: number } | null = null;

  function onscroll() {
    if (!viewport) return;
    if (aim !== null && Math.abs(viewport.scrollTop - aim.at) > 1) aim = null;
    scrollTop = viewport.scrollTop;
    onscrolled?.(scrollTop);
  }

  /** Scrolls so that item `i` is visible, of one higher than the view its start; `align` "start" puts it at the top. */
  export function scrollToIndex(i: number, align: "start" | "nearest" = "nearest") {
    if (!viewport || i < 0 || i >= items.length) return;
    const index = sync(items);
    const y = pad + index.offset(i);
    const h = index.height(i);
    if (align === "start" || h > viewHeight || y < viewport.scrollTop) {
      viewport.scrollTop = y;
    } else if (y + h > viewport.scrollTop + viewHeight) {
      viewport.scrollTop = y + h - viewHeight;
    }
    scrollTop = viewport.scrollTop;
    aim = { of: key(items[i]), align, at: scrollTop, until: performance.now() + AIM_MS };
  }

  /** Ends a running fold: the parts show as the items say. Its promises tell where it was going, or `null` when it was
   *  cut short (the list is gone). */
  function stop(cut = false) {
    if (running) {
      cancelAnimationFrame(running.frame);
      for (const done of running.done) done(cut ? null : running.open);
    }
    running = null;
    regions = [];
    opened = 1;
    regionItems = null;
  }

  onDestroy(() => stop(true));

  // A new list of items (the fold applied, a patch): what folded is over.
  $effect.pre(() => {
    const now = items;
    untrack(() => {
      if (regionItems !== null && now !== regionItems) stop();
    });
  });

  /**
   * Lets the items from `start` on, `count` each, glide open (`opening`, the items are in the list already) or shut
   * (they are still in the list; the caller takes them out once the promise says they ended shut) over `duration`
   * ms. The same parts again turn a running fold around from where it is; every promise of it then tells where it
   * ended (`true`: open), or `null` if the list went away first. Resolves at once without a duration.
   */
  export function fold(parts: { start: number; count: number }[], opening: boolean, duration: number): Promise<boolean | null> {
    if (duration <= 0 || parts.length === 0) {
      stop();
      return Promise.resolve(opening);
    }
    const same =
      running !== null &&
      regions.length === parts.length &&
      regions.every((r, k) => r.start === parts[k].start && r.count === parts[k].count);
    if (!same) {
      stop();
      const index = sync(items);
      regions = parts.map(({ start, count }) => {
        const full = index.offset(start + count) - index.offset(start);
        return { start, count, full, span: Math.min(full, viewHeight) };
      });
      opened = opening ? 0 : 1;
      regionItems = items;
    }
    const from = opened;
    const to = opening ? 1 : 0;
    const time = duration * Math.abs(to - from);
    const begun = performance.now();
    const done: ((open: boolean | null) => void)[] = running?.done ?? [];
    if (running) cancelAnimationFrame(running.frame);
    const promise = new Promise<boolean | null>((resolve) => done.push(resolve));
    const step = () => {
      const t = time <= 0 ? 1 : Math.min(1, (performance.now() - begun) / time);
      // ease-out
      opened = from + (to - from) * (1 - (1 - t) * (1 - t));
      if (t < 1) {
        if (running) running.frame = requestAnimationFrame(step);
        return;
      }
      const finished = running?.done ?? [];
      running = null;
      if (opening) {
        regions = [];
        opened = 1;
        regionItems = null;
      }
      for (const resolve of finished) resolve(opening);
    };
    running = { frame: requestAnimationFrame(step), open: opening, done };
    return promise;
  }

  /** Sets the scroll position. */
  export function scrollTo(y: number) {
    if (!viewport) return;
    aim = null;
    viewport.scrollTop = y;
    scrollTop = viewport.scrollTop;
  }

  /** The scrolling element. */
  export function element(): HTMLDivElement | undefined {
    return viewport;
  }

  /** The total height of the items. */
  export function totalHeight(): number {
    return total;
  }

  /** Where item `i` starts, from the top of the list; read in an effect or derived, it runs again when heights
   *  change. */
  export function offset(i: number): number {
    return pad + current.index.offset(i);
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions (a tree with the focus) -->
<div
  class="viewport"
  class:wide={width > 0}
  class:held={active !== undefined}
  bind:this={viewport}
  use:overlayScroll={{ marks, onmark }}
  use:holdFocus={active !== undefined}
  {onscroll}
  {onkeydown}
  {role}
  aria-label={label}
  tabindex={active === undefined ? undefined : 0}
  aria-activedescendant={active ?? undefined}
>
  <div class="pad" style:height="{pad}px"></div>
  <div class="spacer" style:height="{total}px" style:min-width={width > 0 ? `${width}px` : undefined}>
    <div class="window" style:transform="translateY({top}px)">
      {#each visible as { it, i } (key(it))}
        {@const moved = regions.length > 0 ? look(i) : null}
        {@const away = i < range.start || i >= range.end}
        <div
          class="item"
          class:away
          style:top={away ? `${current.index.offset(i) - top}px` : undefined}
          class:gone={moved !== null && moved.cut > 0 && moved.cut >= current.index.height(i)}
          data-index={i}
          data-key={key(it)}
          use:observe={key(it)}
          role={role === "list" ? "listitem" : "none"}
          style:transform={moved && moved.y !== 0 ? `translateY(${moved.y}px)` : undefined}
          style:clip-path={moved && moved.cut > 0 ? `inset(0 0 ${moved.cut}px 0)` : undefined}
        >
          {@render item(it, i)}
        </div>
      {/each}
    </div>
    {#if overlay}{@render overlay()}{/if}
  </div>
  <div class="tail" style:height="{tail}px"></div>
</div>

<style>
  .viewport {
    height: 100%;
    overflow-y: auto;
    overscroll-behavior: none;
    overflow-x: hidden;
    position: relative;
    overflow-anchor: none;
  }
  /* The row the keys are at shows the focus. */
  .viewport.held {
    outline: none;
  }
  .viewport.wide {
    overflow-x: auto;
    overscroll-behavior: none;
  }
  .spacer {
    position: relative;
  }
  /* Cut off entirely while its part folds: no hover, no clicks. */
  .item.gone {
    pointer-events: none;
  }
  /* Beside the items in sight, at its own place. */
  .item.away {
    position: absolute;
    left: 0;
    right: 0;
  }
  .window {
    position: absolute;
    left: 0;
    right: 0;
    top: 0;
    /* No will-change: transform. Under WebKitGTK without GPU the list scrolled with it at 0.64 of CodeMirror's
       frame rate, without it at 0.88. */
  }
</style>
