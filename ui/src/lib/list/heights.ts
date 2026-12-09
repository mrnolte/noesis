// Positive item heights and their prefix sums in a Fenwick tree; updates and offset lookup cost O(log n).

export class HeightIndex {
  private heights: Float64Array;
  private tree: Float64Array;

  constructor(heights: ArrayLike<number>) {
    this.heights = Float64Array.from(heights);
    this.tree = new Float64Array(this.heights.length + 1);
    // Linear build.
    for (let i = 0; i < this.heights.length; i++) {
      const at = i + 1;
      this.tree[at] += this.heights[i];
      const parent = at + (at & -at);
      if (parent <= this.heights.length) this.tree[parent] += this.tree[at];
    }
  }

  /**
   * Replaces a range, copying unaffected heights by position and rebuilding the tree in linear time.
   */
  splice(start: number, deleteCount: number, heights: ArrayLike<number>): HeightIndex {
    const from = Math.max(0, Math.min(start, this.heights.length));
    const removed = Math.max(0, Math.min(deleteCount, this.heights.length - from));
    const next = new Float64Array(this.heights.length - removed + heights.length);
    next.set(this.heights.subarray(0, from));
    next.set(heights, from);
    next.set(this.heights.subarray(from + removed), from + heights.length);
    return new HeightIndex(next);
  }

  get length(): number {
    return this.heights.length;
  }

  /** The height of item `i`. */
  height(i: number): number {
    return this.heights[i] ?? 0;
  }

  /** Sets the height of item `i`; returns whether it changed. */
  set(i: number, height: number): boolean {
    const delta = height - this.heights[i];
    if (i < 0 || i >= this.heights.length || delta === 0) return false;
    this.heights[i] = height;
    for (let at = i + 1; at <= this.heights.length; at += at & -at) this.tree[at] += delta;
    return true;
  }

  /** The top of item `i`: the sum of the heights before it. */
  offset(i: number): number {
    let sum = 0;
    for (let at = Math.min(i, this.heights.length); at > 0; at -= at & -at) sum += this.tree[at];
    return sum;
  }

  /** The height of all items. */
  total(): number {
    return this.offset(this.heights.length);
  }

  /** The item at offset `y`: the last one whose top is at most `y`. */
  find(y: number): number {
    if (this.heights.length === 0) return 0;
    let at = 0;
    let rest = y;
    let step = 1;
    while (step * 2 <= this.heights.length) step *= 2;
    for (; step > 0; step >>= 1) {
      const next = at + step;
      if (next <= this.heights.length && this.tree[next] <= rest) {
        at = next;
        rest -= this.tree[next];
      }
    }
    return Math.min(at, this.heights.length - 1);
  }
}

/**
 * The index for the items `next`, from `index` for the items `before`: items with the same keys at the start
 * and the end keep their heights by position, `height` is asked only for the items between.
 */
export function reindex<T>(
  index: HeightIndex,
  before: T[],
  next: T[],
  key: (item: T) => string,
  height: (item: T) => number,
): HeightIndex {
  const max = Math.min(before.length, next.length);
  let start = 0;
  while (start < max && key(before[start]) === key(next[start])) start++;
  let end = 0;
  while (end < max - start && key(before[before.length - 1 - end]) === key(next[next.length - 1 - end])) end++;
  const changed: number[] = [];
  for (let i = start; i < next.length - end; i++) changed.push(height(next[i]));
  return index.splice(start, before.length - start - end, changed);
}
