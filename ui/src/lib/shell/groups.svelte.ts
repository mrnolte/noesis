// Split-tree leaves are editor groups with ordered tab ids and an active tab. Each tab belongs to at most
// one group; empty groups collapse unless they are the last group. Pinned tabs lead each bar.
// The tab contents (target, mode, folding) stay in Workspace.tabs.

/** Side by side (`row`: left | right) or one above the other (`column`: top / bottom). */
type SplitDir = "row" | "column";

export type EditorNode = { type: "group"; id: string } | { type: "split"; dir: SplitDir; share: number; a: EditorNode; b: EditorNode };

export interface Group {
  id: string;
  /** Tab ids in the order of the tab bar. */
  tabs: string[];
  active: string | null;
}

/** Where a new group goes next to an existing one. */
export type Side = "left" | "right" | "top" | "bottom";

/** The smallest share of a split side by dragging the divider. */
export const MIN_SHARE = 0.1;

export class EditorGroups {
  root: EditorNode = $state({ type: "group", id: "g1" });
  groups: Group[] = $state([{ id: "g1", tabs: [], active: null }]);
  /** The group that has the focus: new tabs open there, Ctrl+Tab and Ctrl+F4 act there. */
  focused: string = $state("g1");
  /** The pinned tabs, across all groups. */
  pinned: string[] = $state([]);
  private next = 2;

  group(id: string): Group | undefined {
    return this.groups.find((g) => g.id === id);
  }

  /** The group tab `tab` is in. */
  groupOf(tab: string): Group | undefined {
    return this.groups.find((g) => g.tabs.includes(tab));
  }

  /** The active tab of the focused group. */
  get active(): string | null {
    return this.group(this.focused)?.active ?? null;
  }

  /** Makes `tab` the active tab of its group and focuses that group. */
  activate(tab: string) {
    const group = this.groupOf(tab);
    if (!group) return;
    group.active = tab;
    this.focused = group.id;
  }

  isPinned(tab: string): boolean {
    return this.pinned.includes(tab);
  }

  /** The group and place of `tab` in its bar. */
  position(tab: string): { group: string; index: number } | null {
    const group = this.groupOf(tab);
    return group ? { group: group.id, index: group.tabs.indexOf(tab) } : null;
  }

  /** Pins or unpins `tab`: it goes to the end of the pinned tabs of its group, or to the start of the others. */
  pin(tab: string, on: boolean) {
    const group = this.groupOf(tab);
    if (!group || this.isPinned(tab) === on) return;
    this.pinned = on ? [...this.pinned, tab] : this.pinned.filter((t) => t !== tab);
    const rest = group.tabs.filter((t) => t !== tab);
    const at = rest.filter((t) => this.isPinned(t)).length;
    group.tabs = [...rest.slice(0, at), tab, ...rest.slice(at)];
  }

  /** `at` in `rest` (a bar without `tab`) kept on the side of the pinned tabs that `tab` belongs to. */
  private clamp(rest: string[], tab: string, at: number): number {
    const pinned = rest.filter((t) => this.isPinned(t)).length;
    const index = Math.max(0, Math.min(at, rest.length));
    return this.isPinned(tab) ? Math.min(index, pinned) : Math.max(index, pinned);
  }

  /** The other group, if there are exactly two (Move to Opposite Group). */
  opposite(group: string): string | null {
    return this.groups.length === 2 ? (this.groups.find((g) => g.id !== group)?.id ?? null) : null;
  }

  /** Where the other group is, if there are exactly two. */
  oppositeSide(group: string): "left" | "right" | "above" | "below" | null {
    const { root } = this;
    if (this.opposite(group) === null || root.type !== "split") return null;
    const first = root.a.type === "group" && root.a.id === group;
    return root.dir === "row" ? (first ? "right" : "left") : first ? "below" : "above";
  }

  /** The group right of `group`: the first group of the right part of the nearest row split it is left in. */
  rightOf(group: string): string | null {
    const path: EditorNode[] = [];
    const find = (node: EditorNode): boolean => {
      path.push(node);
      if (node.type === "group" ? node.id === group : find(node.a) || find(node.b)) return true;
      path.pop();
      return false;
    };
    if (!find(this.root)) return null;
    for (let i = path.length - 2; i >= 0; i--) {
      const split = path[i];
      if (split.type === "split" && split.dir === "row" && split.a === path[i + 1]) {
        let node = split.b;
        while (node.type === "split") node = node.a;
        return node.id;
      }
    }
    return null;
  }

  focus(group: string) {
    if (this.group(group)) this.focused = group;
  }

  /** Opens `tab` in the focused group after its active tab, or activates it where it is. */
  add(tab: string) {
    if (this.groupOf(tab)) return this.activate(tab);
    const group = this.group(this.focused) ?? this.groups[0];
    const at = this.clamp(group.tabs, tab, group.active === null ? group.tabs.length : group.tabs.indexOf(group.active) + 1);
    group.tabs = [...group.tabs.slice(0, at), tab, ...group.tabs.slice(at)];
    group.active = tab;
    this.focused = group.id;
  }

  /** Closes `tab`: its neighbour becomes active; an emptied group goes unless it is the last one. It is no longer
   *  pinned. */
  remove(tab: string, collapse = true) {
    const group = this.groupOf(tab);
    if (!group) return;
    if (this.isPinned(tab)) this.pinned = this.pinned.filter((t) => t !== tab);
    const index = group.tabs.indexOf(tab);
    group.tabs = group.tabs.filter((t) => t !== tab);
    if (group.active === tab) group.active = group.tabs[Math.min(index, group.tabs.length - 1)] ?? null;
    if (collapse && group.tabs.length === 0 && this.groups.length > 1) this.drop(group.id);
  }

  /** Groups whose panes may be remounted when removing the listed tabs collapses a split. */
  remountedWhenRemoving(tabs: ReadonlySet<string>): Group[] {
    if (this.root.type === "group") return [];
    const remounted = new Set<Group>();
    const remaining = (node: EditorNode): Group[] => {
      if (node.type === "group") {
        const group = this.group(node.id);
        return group && (group.tabs.length === 0 || group.tabs.some((id) => !tabs.has(id))) ? [group] : [];
      }
      const a = remaining(node.a);
      const b = remaining(node.b);
      if (a.length === 0 || b.length === 0) for (const group of [...a, ...b]) remounted.add(group);
      return [...a, ...b];
    };
    remaining(this.root);
    return [...remounted];
  }

  /** Moves `tab` into group `to` before position `index` (of `to`'s tabs as they are now), and activates it. */
  move(tab: string, to: string, index: number) {
    const from = this.groupOf(tab);
    const target = this.group(to);
    if (!from || !target) return;
    let at = Math.max(0, Math.min(index, target.tabs.length));
    if (from === target) {
      const old = from.tabs.indexOf(tab);
      if (old < at) at -= 1;
      const rest = from.tabs.filter((t) => t !== tab);
      at = this.clamp(rest, tab, at);
      from.tabs = [...rest.slice(0, at), tab, ...rest.slice(at)];
      return this.activate(tab);
    }
    at = this.clamp(target.tabs, tab, at);
    target.tabs = [...target.tabs.slice(0, at), tab, ...target.tabs.slice(at)];
    const old = from.tabs.indexOf(tab);
    from.tabs = from.tabs.filter((t) => t !== tab);
    if (from.active === tab) from.active = from.tabs[Math.min(old, from.tabs.length - 1)] ?? null;
    if (from.tabs.length === 0) this.drop(from.id);
    this.activate(tab);
  }

  /** Whether `tab` (here or from another window) can go to a new group at a side of `beside`: not if it is the only
   *  tab there. */
  canSplit(tab: string, beside: string): boolean {
    const group = this.group(beside);
    return group !== undefined && !(group.tabs.length === 1 && group.tabs[0] === tab);
  }

  /** Puts `tab`, which is in no group (from another window, reopened), into group `to` before `index`, or into the
   *  focused group as a new tab there if `to` is gone, and activates it; `pinned` pins it. */
  insert(tab: string, to: string, index: number, pinned = false) {
    if (this.groupOf(tab)) return;
    if (pinned && !this.isPinned(tab)) this.pinned = [...this.pinned, tab];
    const target = this.group(to);
    if (!target) return this.add(tab);
    const at = this.clamp(target.tabs, tab, index);
    target.tabs = [...target.tabs.slice(0, at), tab, ...target.tabs.slice(at)];
    this.activate(tab);
  }

  /** Moves `tab` into a new group at `side` of group `beside`, half of its room; returns the new group's id. */
  split(tab: string, beside: string, side: Side): string | null {
    if (!this.canSplit(tab, beside)) return null;
    const id = `g${this.next++}`;
    const from = this.groupOf(tab);
    if (from) {
      const old = from.tabs.indexOf(tab);
      from.tabs = from.tabs.filter((t) => t !== tab);
      if (from.active === tab) from.active = from.tabs[Math.min(old, from.tabs.length - 1)] ?? null;
    }
    this.groups = [...this.groups, { id, tabs: [tab], active: tab }];
    const node: EditorNode = { type: "group", id };
    const dir: SplitDir = side === "left" || side === "right" ? "row" : "column";
    const first = side === "left" || side === "top";
    this.root = replace(this.root, beside, (old) => ({ type: "split", dir, share: 0.5, a: first ? node : old, b: first ? old : node }));
    if (from && from.tabs.length === 0) this.drop(from.id);
    this.focused = id;
    return id;
  }

  /** Sets the share of the first part of the split at `path` (`a`/`b` steps from the root), kept above the minimum. */
  resize(path: ("a" | "b")[], share: number) {
    const node = at(this.root, path);
    if (node?.type === "split") node.share = Math.min(1 - MIN_SHARE, Math.max(MIN_SHARE, share));
  }

  /** A detached snapshot for persistence. */
  snapshot(): { root: EditorNode; groups: Group[]; focused: string; pinned: string[] } {
    return {
      root: $state.snapshot(this.root) as EditorNode,
      groups: this.groups.map((g) => ({ id: g.id, tabs: [...g.tabs], active: g.active })),
      focused: this.focused,
      pinned: [...this.pinned],
    };
  }

  /** Builds the groups again from a kept state with only the tabs of `tabs`: groups without tabs and the
   *  parts of the tree that name no group go; nothing left gives one empty group. */
  restore(kept: { root: EditorNode; groups: Group[]; focused: string; pinned: string[] }, tabs: Set<string>) {
    // Each tab in one group only, each group once.
    const taken = new Set<string>();
    const groups: Group[] = [];
    for (const g of kept.groups) {
      if (groups.some((o) => o.id === g.id)) continue;
      const shown: string[] = [];
      for (const t of g.tabs) {
        if (!tabs.has(t) || taken.has(t)) continue;
        taken.add(t);
        shown.push(t);
      }
      if (shown.length === 0) continue;
      groups.push({ id: g.id, tabs: shown, active: g.active !== null && shown.includes(g.active) ? g.active : shown[0] });
    }
    let root: EditorNode | null = once(kept.root, new Set());
    for (const id of root === null ? [] : groupIds(root)) {
      if (root !== null && !groups.some((g) => g.id === id)) root = without(root, id);
    }
    const placed = new Set(root === null ? [] : groupIds(root));
    const shown = groups.filter((g) => placed.has(g.id));
    if (root === null || shown.length === 0) {
      this.reset();
      return;
    }
    this.root = root;
    this.groups = shown;
    this.focused = placed.has(kept.focused) ? kept.focused : firstGroup(root);
    const all = new Set(shown.flatMap((g) => g.tabs));
    this.pinned = kept.pinned.filter((t) => all.has(t));
    this.next = Math.max(1, ...shown.map((g) => Number(g.id.replace(/^g/, "")) || 0)) + 1;
  }

  /** One empty group, as for a new project. */
  reset() {
    this.root = { type: "group", id: "g1" };
    this.groups = [{ id: "g1", tabs: [], active: null }];
    this.focused = "g1";
    this.pinned = [];
    this.next = 2;
  }

  /** Removes group `id` from the tree: its sibling takes the place of their split. */
  private drop(id: string) {
    this.groups = this.groups.filter((g) => g.id !== id);
    this.root = without(this.root, id) ?? { type: "group", id: this.groups[0]?.id ?? "g1" };
    if (this.focused === id) this.focused = firstGroup(this.root);
  }
}

/** The tree with the group `id` replaced by what `make` makes of it. */
function replace(node: EditorNode, id: string, make: (old: EditorNode) => EditorNode): EditorNode {
  if (node.type === "group") return node.id === id ? make(node) : node;
  return { ...node, a: replace(node.a, id, make), b: replace(node.b, id, make) };
}

/** The tree without group `id`; `null` if nothing is left. */
function without(node: EditorNode, id: string): EditorNode | null {
  if (node.type === "group") return node.id === id ? null : node;
  const a = without(node.a, id);
  const b = without(node.b, id);
  if (a === null) return b;
  if (b === null) return a;
  return { ...node, a, b };
}

function at(node: EditorNode, path: ("a" | "b")[]): EditorNode | null {
  let current: EditorNode = node;
  for (const step of path) {
    if (current.type !== "split") return null;
    current = current[step];
  }
  return current;
}

/** The ids of the groups of `node`, from the left and top. */
function groupIds(node: EditorNode): string[] {
  return node.type === "group" ? [node.id] : [...groupIds(node.a), ...groupIds(node.b)];
}

/** The first group of `node`, from the left and top. */
function firstGroup(node: EditorNode): string {
  return node.type === "group" ? node.id : firstGroup(node.a);
}

/** `node` with each group in its first leaf only; a split that loses a side gives way to the other. */
function once(node: EditorNode, seen: Set<string>): EditorNode | null {
  if (node.type === "group") {
    if (seen.has(node.id)) return null;
    seen.add(node.id);
    return node;
  }
  const a = once(node.a, seen);
  const b = once(node.b, seen);
  return a && b ? { ...node, a, b } : (a ?? b);
}
