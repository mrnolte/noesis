// Tool-tree state: open paths, paged levels, selection and flat filter matches. Rows are keyed by path so an entity
// with several parents can appear under each. The core supplies the hierarchy; this model caches loaded pages.
//
// Every level, the top one too, loads page by page. An answer counts only while the content it was asked for is
// current: a full refresh makes every older answer stale, a refresh of one level the older answers for that level.

import { Requests, type Ticket } from "../async/requests";
import { Selection, type Press } from "../select/selection.svelte";

/** Where the nodes come from. */
export interface TreeSource<N> {
  /** `limit` children of `node` (of the top level for `null`) from `offset` on, and how many there are. */
  children(node: N | null, offset: number, limit: number): Promise<{ nodes: N[]; total: number }>;
  /** The id of a node among its siblings: an IRI, a path. */
  id(node: N): string;
  /** Whether the node can open. */
  expandable(node: N): boolean;
  /** The nodes matching `text`, at most `limit`, and how many in all. */
  filter(text: string, limit: number): Promise<{ nodes: N[]; total: number }>;
}

/** One row as the list shows it; `node` is null while its page loads (a skeleton row) or could not load (`failed`). */
export interface TreeRow<N> {
  key: string;
  node: N | null;
  depth: number;
  open: boolean;
  expandable: boolean;
  /** The key of the parent row; null at the top. */
  parent: string | null;
  /** The page of this skeleton row could not load: it offers to try again. */
  failed: boolean;
}

/** Rows per request. */
export const PAGE = 200;

/** Matches per filter request. */
const FILTER_LIMIT = 500;

type PageState = "pending" | "loaded" | "failed";

/** Pages of children as they came. */
interface Loaded<N> {
  total: number;
  /** The children by place; holes are pages not loaded yet. */
  nodes: (N | undefined)[];
  pages: Map<number, PageState>;
}

interface Level<N> extends Loaded<N> {
  /** The refreshes of this level; `ticket` is the newest, which the answers for it must still hold. */
  refreshes: Requests;
  ticket: Ticket;
}

/** What a filter shows. */
export interface Filtered<N> {
  text: string;
  nodes: N[];
  total: number;
}

const SEP = "\u0000";

/** What a tree keeps for the saved state. */
export interface TreeSnapshot {
  open: string[];
  selected: string | null;
  /** The selected rows. */
  selection?: string[];
  /** Where each of these rows was among its siblings, so a rebuilt tree loads the page that holds it. */
  places?: Record<string, number>;
}

/** A level of its own, with no refresh asked yet. */
function level<N>(loaded: Loaded<N> = { total: 0, nodes: [], pages: new Map() }): Level<N> {
  const refreshes = new Requests();
  return { ...loaded, refreshes, ticket: refreshes.next() };
}

export class TreeModel<N> {
  /** Whether the top level has come. */
  ready = $state(false);
  /** The row with the focus: the keys move it, a click sets it. */
  selected: string | null = $state(null);
  /** The selected rows; one row is selected with the focus. */
  readonly selection = new Selection();
  /** Counts the rows opened up to and selected from outside (Locate, Select in …): the tree scrolls to them. */
  revealed = $state(0);
  filtered: Filtered<N> | null = $state(null);
  private open = $state(new Set<string>());
  /** The loaded levels by the key of their parent row; `null` is the top level. */
  private levels = $state(new Map<string | null, Level<N>>());
  private source: TreeSource<N>;
  /** Full loads and refreshes: an answer holds while its content is current. */
  private contents = new Requests();
  private content: Ticket = this.contents.next();
  private filters = new Requests();
  /** The pages coming now, by level and page: a second ask waits for the same answer. */
  private coming = new Map<string, { content: Ticket; ticket: Ticket; loaded: Promise<boolean> }>();

  constructor(source: TreeSource<N>) {
    this.source = source;
  }

  readonly rows: TreeRow<N>[] = $derived.by(() => this.flatten());

  /** The nodes of the top level loaded so far. */
  get roots(): N[] {
    return (this.levels.get(null)?.nodes ?? []).filter((n): n is N => n !== undefined);
  }

  /** The key of `node` below the row `parent`. */
  key(parent: string | null, node: N): string {
    const id = this.source.id(node);
    return parent === null ? id : `${parent}${SEP}${id}`;
  }

  /** The keys of the path to the row `key`, top first. */
  path(key: string): string[] {
    const parts = key.split(SEP);
    return parts.map((_, i) => parts.slice(0, i + 1).join(SEP));
  }

  isOpen(key: string): boolean {
    return this.open.has(key);
  }

  /** The tree is gone: no answer counts any more. */
  dispose() {
    this.contents.end();
    this.filters.end();
  }

  /** Loads the top level anew. */
  async load() {
    this.content = this.contents.next();
    this.levels = new Map();
    await this.page(null, null, 0);
    if (this.content.current) this.ready = true;
  }

  /** Opens or closes `row`. */
  async toggle(row: TreeRow<N>) {
    if (row.open) this.collapse(row.key);
    else await this.expand(row);
  }

  /** Opens `row`; its first page loads, or loads again if it could not load before. */
  async expand(row: TreeRow<N>) {
    if (!row.node || !row.expandable || this.open.has(row.key)) return;
    this.open = new Set([...this.open, row.key]);
    const state = this.levels.get(row.key)?.pages.get(0);
    if (state === undefined || state === "failed") await this.page(row.key, row.node, 0);
  }

  collapse(key: string) {
    if (!this.open.has(key)) return;
    const next = new Set(this.open);
    next.delete(key);
    this.open = next;
    this.settle();
  }

  /** Collapse All. */
  collapseAll() {
    this.open = new Set();
    this.settle();
  }

  /** A skeleton row whose page could not load: its page loads again. */
  async retry(row: TreeRow<N>) {
    const at = this.placeOf(row.key);
    if (at === null) return;
    const node = row.parent === null ? null : this.nodeOf(row.parent);
    if (row.parent !== null && node === null) return;
    await this.page(row.parent, node, Math.floor(at / PAGE));
  }

  /** The rows of `ids` from the top down (each the id of a node below the one before), and the place of each among
   *  the children of the one before (the first among the top level): their pages are loaded, they open but the
   *  last, which is selected („Locate“, „Select in Entities Window“). A filter in the way is cleared first. Returns
   *  the key of the last, or `null` if one is not there. */
  async revealPlaces(ids: string[], places: number[]): Promise<string | null> {
    if (this.filtered) await this.filter("");
    const key = await this.openPath(ids, places);
    if (key === null) return null;
    this.selected = key;
    this.selection.only(key);
    this.revealed++;
    return key;
  }

  /** The open rows, the focus and the selection, with the place of each among its siblings, to keep while the tool
   *  window is rebuilt or the project closes. */
  snapshot(): TreeSnapshot {
    const selection = [...this.selection.keys];
    const places: Record<string, number> = {};
    for (const key of [...this.open, ...selection, ...(this.selected === null ? [] : [this.selected])]) {
      const at = this.placeOf(key);
      if (at !== null) places[key] = at;
    }
    return { open: [...this.open], selected: this.selected, selection, places };
  }

  /** Opens again the rows of `open` and selects `selection`, else `selected`, as far as they are there: the pages
   *  that `places` names for them load. */
  async restore(open: string[], selected: string | null, selection: string[] = [], places: Record<string, number> = {}) {
    const ids = (key: string) => key.split(SEP);
    const where = (key: string) => this.path(key).map((k) => places[k] ?? -1);
    const keys = [...open].sort((a, b) => ids(a).length - ids(b).length);
    for (const key of keys) {
      if (this.open.has(key)) continue;
      const found = await this.openPath(ids(key), where(key));
      if (found === null) continue;
      const row = this.rows.find((r) => r.key === found);
      if (row) await this.expand(row);
    }
    const wanted = [...selection, ...(selected === null ? [] : [selected])];
    for (const key of wanted) await this.openPath(ids(key), where(key));
    const there = new Set(this.nodeKeys());
    const kept = selection.filter((key) => there.has(key));
    if (selected !== null && there.has(selected)) this.selected = selected;
    if (kept.length > 0) {
      this.selection.keys = kept;
      this.selection.anchor = this.selected ?? kept[0];
      this.selection.focus = this.selected;
    } else if (this.selected !== null) this.selection.only(this.selected);
  }

  /** The keys of the rows with a node, in the order of the tree: what a selection spans. */
  nodeKeys(): string[] {
    return this.rows.filter((r) => r.node !== null).map((r) => r.key);
  }

  /** A press on the row `key`: alone, added with Ctrl/Cmd, a range with Shift. */
  press(key: string, press: Press) {
    this.selection.press(key, press, this.nodeKeys());
    this.selected = key;
  }

  /** The selected rows with their nodes, in the order of the tree; the focused row if none is selected. */
  selectedRows(): TreeRow<N>[] {
    const keys = new Set(this.selection.keys.length > 0 ? this.selection.keys : this.selected !== null ? [this.selected] : []);
    return this.rows.filter((r) => r.node !== null && keys.has(r.key));
  }

  /** „Expand Selected“: the row `key` and everything below, each node once and at most `max` of them; the pages of
   *  each level it opens load as far as the bound allows. */
  async expandAll(key: string, max = 2000) {
    const seen = new Set<string>();
    const queue = [key];
    while (queue.length > 0 && seen.size < max) {
      const next = queue.shift() as string;
      const row = this.rows.find((r) => r.key === next);
      if (!row?.node || !row.expandable) continue;
      const id = this.source.id(row.node);
      // A cycle (A ⊑ B ⊑ A) would open forever: every node opens once.
      if (seen.has(id)) continue;
      seen.add(id);
      await this.expand(row);
      const total = this.levels.get(next)?.total ?? 0;
      for (let page = 1; page * PAGE < total && seen.size + queue.length < max; page++) await this.page(next, row.node, page);
      for (const child of this.levels.get(next)?.nodes ?? []) if (child) queue.push(this.key(next, child));
    }
  }

  /** Loads the pages of the skeleton rows between `from` and `to`; not those that could not load (their row offers
   *  to try again). */
  async fill(from: number, to: number) {
    const wanted = new Map<string | null, Set<number>>();
    for (const row of this.rows.slice(from, to)) {
      if (row.node !== null || row.failed) continue;
      const at = this.placeOf(row.key);
      if (at === null) continue;
      const pages = wanted.get(row.parent) ?? new Set<number>();
      pages.add(Math.floor(at / PAGE));
      wanted.set(row.parent, pages);
    }
    const loads: Promise<boolean>[] = [];
    for (const [parent, pages] of wanted) {
      const node = parent === null ? null : this.nodeOf(parent);
      if (parent !== null && node === null) continue;
      for (const page of pages) if (this.levels.get(parent)?.pages.get(page) === undefined) loads.push(this.page(parent, node, page));
    }
    await Promise.all(loads);
  }

  /** The model changed: every loaded page again, swapped in at once so nothing flickers; open rows stay open. */
  async refresh() {
    const content = (this.content = this.contents.next());
    const fresh = new Map<string | null, Loaded<N>>();
    // Top down, so the node of a level is known before its children load.
    // Open rows without a level (their node was gone meanwhile) get their first page, as do rows opened during this.
    const done = new Set<string | null>();
    for (;;) {
      const next = [...this.levels.keys(), ...this.open].filter((key) => !done.has(key)).sort((a, b) => depth(a) - depth(b));
      if (next.length === 0) break;
      const key = next[0];
      done.add(key);
      const node = key === null ? null : this.find(key, fresh);
      if (key !== null && node === null) continue;
      const old = this.levels.get(key);
      if (old === undefined && node !== null && !this.source.expandable(node)) continue;
      const pages = old === undefined ? [0] : [...old.pages.keys()];
      await Promise.all(pages.map((page) => this.fetchOrFail(fresh, key, node, page)));
      if (!content.current) return;
    }
    if (!fresh.has(null)) await this.fetchOrFail(fresh, null, null, 0);
    if (!content.current) return;
    this.levels = new Map([...fresh].map(([key, loaded]) => [key, level(loaded)]));
    this.ready = true;
    this.settle();
    if (this.filtered) await this.filter(this.filtered.text);
  }

  /** Loads again only the levels of the nodes that `match` (changed folders); the others stay. A newer refresh of a
   *  level wins over an older one, whichever answers first. */
  async refreshLevels(match: (node: N) => boolean) {
    const content = this.content;
    const asked: { key: string; ticket: Ticket; level: Level<N> }[] = [];
    for (const [key, old] of this.levels) {
      if (key === null) continue;
      const node = this.nodeOf(key);
      if (!node || !match(node)) continue;
      const ticket = old.refreshes.next();
      const into = new Map<string | null, Loaded<N>>();
      await Promise.all([...old.pages.keys()].map((page) => this.fetchOrFail(into, key, node, page)));
      const loaded = into.get(key);
      if (loaded) asked.push({ key, ticket, level: { ...loaded, refreshes: old.refreshes, ticket } });
    }
    if (!content.current) return;
    const next = new Map(this.levels);
    let changed = false;
    for (const { key, ticket, level } of asked) {
      if (!ticket.current) continue;
      next.set(key, level);
      changed = true;
    }
    if (!changed) return;
    this.levels = next;
    this.settle();
  }

  /** Shows the matches of `text`, or the tree again for an empty text. */
  async filter(text: string) {
    const ticket = this.filters.next();
    if (text.trim() === "") {
      this.filtered = null;
      this.settle();
      return;
    }
    const found = await this.source.filter(text, FILTER_LIMIT);
    if (!ticket.current) return;
    this.filtered = { text, nodes: found.nodes, total: found.total };
    this.settle();
  }

  /** The node of the row `key`, if loaded. */
  nodeOf(key: string): N | null {
    if (this.filtered && key.startsWith(SEP)) {
      return this.filtered.nodes.find((n) => `${SEP}${this.source.id(n)}` === key) ?? null;
    }
    return this.find(key, this.levels);
  }

  /** The selection and the focus keep to the rows that show: a row folded or filtered away leaves them; the focus goes
   *  to the nearest row above it that shows. */
  private settle() {
    const keys = this.nodeKeys();
    this.selection.retain(keys);
    const there = new Set(keys);
    if (this.selected !== null && !there.has(this.selected)) {
      const above = this.path(this.selected)
        .slice(0, -1)
        .reverse()
        .find((key) => there.has(key));
      this.selected = above ?? null;
    }
    if (this.selection.focus !== null && !there.has(this.selection.focus)) this.selection.focus = this.selected;
  }

  /** Opens the rows down the path of `ids` but the last, loading the page at each of `places` (a negative place:
   *  wherever it is loaded), and returns the key of the last, or `null` if one is not there. */
  private async openPath(ids: string[], places: number[]): Promise<string | null> {
    let parent: string | null = null;
    let node: N | null = null;
    for (let i = 0; i < ids.length; i++) {
      const at = places[i] ?? -1;
      const page = Math.floor(at / PAGE);
      const state = this.levels.get(parent)?.pages.get(page);
      if (at >= 0 && state !== "loaded") await this.page(parent, node, page);
      const key: string = parent === null ? ids[i] : `${parent}${SEP}${ids[i]}`;
      const row = this.rows.find((r) => r.key === key);
      if (!row?.node) return null;
      if (i < ids.length - 1) await this.expand(row);
      parent = key;
      node = row.node;
    }
    return parent;
  }

  /** Where the row `key` is among its siblings, if its level knows; a skeleton row's key says it. */
  private placeOf(key: string): number | null {
    const skeleton = key.lastIndexOf(`${SEP}${SEP}`);
    if (skeleton >= 0) return Number(key.slice(skeleton + 2));
    const cut = key.lastIndexOf(SEP);
    const parent = cut < 0 ? null : key.slice(0, cut);
    const id = cut < 0 ? key : key.slice(cut + 1);
    const at = this.levels.get(parent)?.nodes.findIndex((n) => n !== undefined && this.source.id(n) === id) ?? -1;
    return at < 0 ? null : at;
  }

  /** The node at the path `key` in `levels`. */
  private find(key: string, levels: Map<string | null, Loaded<N>>): N | null {
    let parent: string | null = null;
    let found: N | null = null;
    for (const id of key.split(SEP)) {
      const nodes: (N | undefined)[] = levels.get(parent)?.nodes ?? [];
      found = nodes.find((n) => n !== undefined && this.source.id(n) === id) ?? null;
      if (!found) return null;
      parent = parent === null ? id : `${parent}${SEP}${id}`;
    }
    return found;
  }

  /** Loads page `page` of the children of the row `key` (of the top level for `null`) into the shown levels and says
   *  whether it did. A page that could not load is marked so: its row offers to try again. A page coming already for
   *  the same content is waited for, not asked for twice. */
  private page(key: string | null, node: N | null, page: number): Promise<boolean> {
    const id = `${key ?? ""}${SEP}${page}`;
    const ticket = this.levels.get(key)?.ticket;
    const coming = this.coming.get(id);
    if (coming && coming.content.current && coming.ticket.current && coming.ticket === ticket) return coming.loaded;
    const loaded = this.loadPage(key, node, page).finally(() => {
      if (this.coming.get(id)?.loaded === loaded) this.coming.delete(id);
    });
    const level = this.levels.get(key);
    if (level) this.coming.set(id, { content: this.content, ticket: level.ticket, loaded });
    return loaded;
  }

  private async loadPage(key: string | null, node: N | null, page: number): Promise<boolean> {
    const content = this.content;
    const before = this.levels.get(key) ?? level<N>();
    const pages = new Map(before.pages);
    pages.set(page, "pending");
    const marked = new Map(this.levels);
    marked.set(key, { ...before, pages });
    this.levels = marked;
    const ticket = before.ticket;
    const answered = new Map<string | null, Loaded<N>>();
    let failed = false;
    try {
      await this.fetch(answered, key, node, page);
    } catch {
      failed = true;
    }
    const current = this.levels.get(key);
    // A newer content or a newer refresh of this level came meanwhile: this answer is stale. Its mark goes, so the
    // page is asked for again where it is still wanted.
    if (!content.current || !ticket.current || current === undefined) {
      if (current?.pages.get(page) === "pending" && current.ticket === ticket) this.mark(key, page, null);
      return false;
    }
    if (failed) {
      this.mark(key, page, "failed");
      return false;
    }
    const answer = answered.get(key);
    if (!answer) return false;
    const latest = new Map(this.levels);
    if (current.total === answer.total) {
      // Other pages of the level may have come meanwhile: they stay.
      const nodes = [...current.nodes];
      nodes.length = answer.total;
      answer.nodes.forEach((child, i) => {
        if (child !== undefined) nodes[i] = child;
      });
      latest.set(key, { ...current, nodes, pages: new Map([...current.pages, [page, "loaded"]]) });
    } else {
      latest.set(key, { ...current, total: answer.total, nodes: answer.nodes, pages: new Map([[page, "loaded"]]) });
    }
    this.levels = latest;
    if (key === null) this.ready = true;
    return true;
  }

  /** Sets the state of page `page` of the level `key`; `null` forgets it. */
  private mark(key: string | null, page: number, state: PageState | null) {
    const current = this.levels.get(key);
    if (!current) return;
    const pages = new Map(current.pages);
    if (state === null) pages.delete(page);
    else pages.set(page, state);
    const next = new Map(this.levels);
    next.set(key, { ...current, pages });
    this.levels = next;
  }

  /** Asks the core for page `page` of the children of `node` and puts it into `levels` under `key`. */
  private async fetch(levels: Map<string | null, Loaded<N>>, key: string | null, node: N | null, page: number) {
    const answer = await this.source.children(node, page * PAGE, PAGE);
    const current = levels.get(key);
    const same = current !== undefined && current.total === answer.total;
    const nodes: (N | undefined)[] = same ? [...current.nodes] : [];
    nodes.length = answer.total;
    answer.nodes.forEach((child, i) => (nodes[page * PAGE + i] = child));
    const pages = new Map(same ? current.pages : []);
    pages.set(page, "loaded");
    levels.set(key, { total: answer.total, nodes, pages });
  }

  /** `fetch`, or page `page` of `key` marked as not loaded when the core could not answer. */
  private async fetchOrFail(levels: Map<string | null, Loaded<N>>, key: string | null, node: N | null, page: number) {
    try {
      await this.fetch(levels, key, node, page);
    } catch {
      const was = levels.get(key) ?? { total: 0, nodes: [], pages: new Map<number, PageState>() };
      levels.set(key, { ...was, pages: new Map([...was.pages, [page, "failed"]]) });
    }
  }

  private flatten(): TreeRow<N>[] {
    if (this.filtered) {
      return this.filtered.nodes.map((node) => ({
        key: `${SEP}${this.source.id(node)}`,
        node,
        depth: 0,
        open: false,
        expandable: false,
        parent: null,
        failed: false,
      }));
    }
    const rows: TreeRow<N>[] = [];
    const walk = (parent: string | null, depth: number) => {
      const at = this.levels.get(parent);
      const nodes = at?.nodes ?? [];
      // The first page could not load: nothing says how many there are, one row offers to try again.
      if (nodes.length === 0 && at?.pages.get(0) === "failed") {
        rows.push({ key: `${parent ?? ""}${SEP}${SEP}0`, node: null, depth, open: false, expandable: false, parent, failed: true });
        return;
      }
      for (let i = 0; i < nodes.length; i++) {
        const node = nodes[i];
        if (node === undefined) {
          // Not loaded yet: a skeleton row keeps the place; its key says where it goes.
          const failed = at?.pages.get(Math.floor(i / PAGE)) === "failed";
          rows.push({ key: `${parent ?? ""}${SEP}${SEP}${i}`, node: null, depth, open: false, expandable: false, parent, failed });
          continue;
        }
        const key = this.key(parent, node);
        const open = this.open.has(key);
        const expandable = this.source.expandable(node);
        rows.push({ key, node, depth, open, expandable, parent, failed: false });
        if (open && expandable) walk(key, depth + 1);
      }
    };
    walk(null, 0);
    return rows;
  }
}

/** How deep the level of `key` lies: the top level first. */
function depth(key: string | null): number {
  return key === null ? 0 : key.split(SEP).length;
}
