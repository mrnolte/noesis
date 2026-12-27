// Shared list/tree selection by unique row keys. Components supply the visible order; anchor starts a Shift range,
// while focus tracks its keyboard endpoint independently of membership in the selection.

/** What a pointer press with modifiers does: Ctrl/Cmd adds or takes away, Shift selects a range. */
export interface Press {
  ctrl: boolean;
  shift: boolean;
}

export class Selection {
  /** The selected keys, in the order they were added; `ordered` gives them in the order of a list. */
  keys: string[] = $state([]);
  /** Where a range starts. */
  anchor: string | null = $state(null);
  /** The row the keyboard is on; a range ends there. */
  focus: string | null = $state(null);

  get size(): number {
    return this.keys.length;
  }

  has(key: string): boolean {
    return this.keys.includes(key);
  }

  /** Whether more than one is selected. */
  get many(): boolean {
    return this.keys.length > 1;
  }

  /** Whether what is done at the row `key` is done to the whole selection: `key` is one of several. */
  spans(key: string): boolean {
    return this.many && this.has(key);
  }

  /** Whether the selection stands apart from `focus`, the row the keyboard is on: several, or one the focus is not on. Then
   *  actions take it, and it shows; else they take the row in focus. */
  stands(focus: string | null): boolean {
    return this.many || (this.size === 1 && !(focus !== null && this.has(focus)));
  }

  /** The selected keys in the order of `order`. */
  ordered(order: readonly string[]): string[] {
    const set = new Set(this.keys);
    return order.filter((key) => set.has(key));
  }

  /** Selects `key` alone (a plain click, a move of the focus without Shift). */
  only(key: string) {
    this.keys = [key];
    this.anchor = key;
    this.focus = key;
  }

  /** Adds `key` or takes it away (Ctrl/Cmd+Click); it becomes the anchor. */
  toggle(key: string) {
    this.keys = this.has(key) ? this.keys.filter((k) => k !== key) : [...this.keys, key];
    this.anchor = key;
    this.focus = key;
  }

  /** Selects from the anchor to `key` in `order` (Shift+Click); without an anchor `key` alone. Ctrl keeps the rest. */
  range(key: string, order: readonly string[], keep = false) {
    const from = this.anchor === null ? -1 : order.indexOf(this.anchor);
    const to = order.indexOf(key);
    if (from < 0 || to < 0) {
      this.only(key);
      return;
    }
    const [a, b] = from <= to ? [from, to] : [to, from];
    const span = order.slice(a, b + 1);
    this.keys = keep ? [...new Set([...this.keys, ...span])] : span;
    this.focus = key;
  }

  /** What a press on `key` does, by its modifiers. */
  press(key: string, press: Press, order: readonly string[]) {
    if (press.shift) this.range(key, order, press.ctrl);
    else if (press.ctrl) this.toggle(key);
    else this.only(key);
  }

  /** Moves the focus `step` rows in `order` and selects from the anchor to it (Shift+↑/↓). Returns the new focus. */
  extend(step: number, order: readonly string[]): string | null {
    const at = this.focus === null ? -1 : order.indexOf(this.focus);
    if (at < 0) {
      const first = step > 0 ? order[0] : order[order.length - 1];
      if (first !== undefined) this.only(first);
      return first ?? null;
    }
    const next = order[Math.max(0, Math.min(order.length - 1, at + step))];
    if (this.anchor === null) this.anchor = this.focus;
    this.range(next, order);
    return next;
  }

  /** Selects every key of `order` (Ctrl+A); the focus stays. */
  all(order: readonly string[]) {
    this.keys = [...order];
    if (this.anchor === null || !order.includes(this.anchor)) this.anchor = order[0] ?? null;
  }

  /** Keeps only the focus (Esc). */
  collapse() {
    this.keys = this.focus !== null && this.has(this.focus) ? [this.focus] : [];
  }

  /** Forgets keys that are no longer in `order` (folded away, filtered, deleted). */
  retain(order: readonly string[]) {
    const there = new Set(order);
    const keys = this.keys.filter((key) => there.has(key));
    if (keys.length !== this.keys.length) this.keys = keys;
    if (this.anchor !== null && !there.has(this.anchor)) this.anchor = keys[0] ?? null;
  }

  clear() {
    this.keys = [];
    this.anchor = null;
  }
}
