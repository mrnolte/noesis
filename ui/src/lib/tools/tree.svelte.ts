// Tool-tree state: open paths, paged levels, selection and flat filter matches. Rows are keyed by path so an entity
// with several parents can appear under each. The core supplies the hierarchy; this model caches loaded pages.
//
// Every level, the top one too, loads page by page. An answer counts only while the content it was asked for is
// current: a full refresh makes every older answer stale, a refresh of one level the older answers for that level.
//
// Whatever loads, an open row that shows has its children: with its row, its first page loads if it has no level.

import { KeyedRequests, Requests, type Ticket } from "../async/requests";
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

/** Pages asked for at the same time when many rows open at once. */
const ASKED_AT_ONCE = 16;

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
  /** Stays through the pages that come into the level. A refresh makes a new one: it asks itself for the pages still
   *  coming, so their answers do not come into the new level any more. */
  version: symbol;
}

/** A page to load: page `page` of the children of `node` below the row `key`. */
interface Wanted<N> {
  key: string | null;
  node: N | null;
  page: number;
}

/** What the source answered for a page; no nodes if it could not. */
interface Answer<N> {
  page: number;
  nodes: N[] | null;
  total: number;
}

/** What a filter shows. */
export interface Filtered<N> {
  text: string;
  nodes: N[];
  total: number;
}

const SEP = "\u0000";

/** The places of the rows of levels among their siblings: by the key of the row above, then by their own. */
type Places = Map<string | null, Map<string, number>>;

/** The key of the row above the row `key`. */
function parentOf(key: string): string | null {
  const cut = key.lastIndexOf(SEP);
  return cut < 0 ? null : key.slice(0, cut);
}

/** What a tree keeps for the saved state. */
export interface TreeSnapshot {
  open: string[];
  selected: string | null;
  /** The selected rows. */
  selection?: string[];
  /** Where each of these rows was among its siblings, so a rebuilt tree loads the page that holds it. */
  places?: Record<string, number>;
}

/** A new level with what is loaded of it. */
function level<N>(loaded: Loaded<N> = { total: 0, nodes: [], pages: new Map() }): Level<N> {
  return { ...loaded, version: Symbol() };
}

/** `level` with its page `page` in the state `state`; `null` forgets it. */
function withMark<N>(level: Level<N>, page: number, state: PageState | null): Level<N> {
  const pages = new Map(level.pages);
  if (state === null) pages.delete(page);
  else pages.set(page, state);
  return { ...level, pages };
}

export class TreeModel<N> {
  /** Whether the top level has come. */
  ready = $state(false);
  /** The row with the focus: the keys move it, a click sets it. */
  selected: string | null = $state(null);
  /** The selected rows; without Ctrl/Cmd the row in focus is one of them. */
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
  /** The refreshes of each level, in the order asked: the newest wins, whichever answers first. */
  private refreshes = new KeyedRequests<string | null>();
  /** The pages coming now, by level and page: a second ask waits for the same answer. */
  private coming = new Map<string, { content: Ticket; version: symbol; loaded: Promise<boolean> }>();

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
    if (this.firstMissing(row.key)) await this.page(row.key, row.node, 0);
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
    const path = this.path(ids.join(SEP));
    const key = path[path.length - 1];
    const there = await this.openRows([], [key], Object.fromEntries(path.map((above, i) => [above, places[i] ?? -1])));
    if (!there.has(key)) return null;
    this.reveal(key);
    return key;
  }

  /** Opens the row `parent` and loads its children up to the node `id`; returns the key of its row, or `null` if
   *  `parent` or `id` is not there. */
  async rowBelow(parent: string, id: string): Promise<string | null> {
    const known: Places = new Map();
    const places = Object.fromEntries(this.path(parent).map((above) => [above, this.placeOf(above, known) ?? -1]));
    if (!(await this.openRows([parent], [], places)).has(parent)) return null;
    const key = `${parent}${SEP}${id}`;
    for (let page = 0; ; page++) {
      if (this.find(key)) return key;
      const [node, level] = [this.find(parent), this.levels.get(parent)];
      if (!node || !level || page * PAGE >= level.total) return null;
      if (level.pages.get(page) !== "loaded" && !(await this.page(parent, node, page))) return null;
    }
  }

  /** Selects the row `key`, which the tree scrolls to. */
  reveal(key: string) {
    this.selected = key;
    this.selection.only(key);
    this.revealed++;
  }

  /** The open rows, the focus and the selection, with the place of each among its siblings, to keep while the tool
   *  window is rebuilt or the project closes. */
  snapshot(): TreeSnapshot {
    const selection = [...this.selection.keys];
    const places: Record<string, number> = {};
    const known: Places = new Map();
    for (const key of [...this.open, ...selection, ...(this.selected === null ? [] : [this.selected])]) {
      const at = this.placeOf(key, known);
      if (at !== null) places[key] = at;
    }
    return { open: [...this.open], selected: this.selected, selection, places };
  }

  /** Opens again the rows of `open` and selects `selection`, else `selected`, as far as they are there: the pages
   *  that `places` names for them load. */
  async restore(open: string[], selected: string | null, selection: string[] = [], places: Record<string, number> = {}) {
    await this.openRows(open, [...selection, ...(selected === null ? [] : [selected])], places);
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

  /** The selected rows with their nodes, in the order of the tree: none if none shows as selected, wherever the keys
   *  are. */
  selectedRows(): TreeRow<N>[] {
    const keys = new Set(this.selection.keys);
    return this.rows.filter((r) => r.node !== null && keys.has(r.key));
  }

  /** „Expand Selected“: the row `key` and everything below, each node once and at most `max` of them; the pages of
   *  each level it opens load as far as the bound allows. One depth opens after the other, at once each, so that the
   *  rows are laid out once per depth. */
  async expandAll(key: string, max = 2000) {
    const seen = new Set<string>();
    const start = this.rows.find((r) => r.key === key);
    let depth: { key: string; node: N }[] = start?.node && start.expandable ? [{ key, node: start.node }] : [];
    while (depth.length > 0 && seen.size < max) {
      const opening = depth.filter(({ node }) => {
        const id = this.source.id(node);
        // A cycle (A ⊑ B ⊑ A) would open forever: every node opens once.
        if (seen.size >= max || !this.source.expandable(node) || seen.has(id)) return false;
        seen.add(id);
        return true;
      });
      this.open = new Set([...this.open, ...opening.map((row) => row.key)]);
      await this.loadPages(opening.filter((row) => this.firstMissing(row.key)).map((row) => ({ ...row, page: 0 })));
      // Collapsed meanwhile, itself or a row above it: nothing below opens.
      const shows = (row: { key: string }) => this.path(row.key).every((above) => this.open.has(above));
      const open = opening.filter(shows);
      let count = seen.size;
      const later: Wanted<N>[] = [];
      for (const row of open) {
        const total = this.levels.get(row.key)?.total ?? 0;
        for (let page = 1; page * PAGE < total && count < max; page++) {
          later.push({ ...row, page });
          count += PAGE;
        }
      }
      await this.loadPages(later);
      depth = open.filter(shows).flatMap((row) =>
        (this.levels.get(row.key)?.nodes ?? []).flatMap((node) => (node === undefined ? [] : [{ key: this.key(row.key, node), node }])),
      );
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
    this.content = this.contents.next();
    // The refreshes still under way belong to the content before.
    this.refreshes.clear();
    if (!(await this.reload(() => true))) return;
    this.ready = true;
    if (this.filtered) await this.filter(this.filtered.text);
  }

  /** Loads again only the levels of the nodes that `match` (changed folders); the others stay. A newer refresh of a
   *  level wins over an older one, whichever answers first. */
  async refreshLevels(match: (node: N) => boolean) {
    await this.reload((node) => node !== null && match(node));
  }

  /** Loads the levels anew whose node `again` names, and swaps them in at once. The tree is walked from the top down
   *  as it will be: the levels of nodes that are gone go too, and an open row without a level (its node was gone
   *  meanwhile) gets its first page. Returns whether the levels are swapped: not if a newer content came, or if
   *  there was nothing to load. */
  private async reload(again: (node: N | null) => boolean): Promise<boolean> {
    const content = this.content;
    const fresh = new Map<string | null, { ticket: Ticket; asked: Set<number>; level: Level<N> }>();
    // Rows open and pages come while others load, so the walk is repeated until it waits for nothing; that one sees
    // the tree as it is now. Each page is asked for once.
    for (let waited = true; waited; ) {
      waited = false;
      const levels = new Map<string | null, Level<N>>();
      const walk: { key: string | null; node: N | null }[] = [{ key: null, node: null }];
      for (const { key, node } of walk) {
        const old = this.levels.get(key);
        let loaded = fresh.get(key);
        const wanted = loaded ? loaded.ticket.current : old ? again(node) : node === null || this.source.expandable(node);
        // The mark of a page whose answer came too late is gone: a level without any starts with its first page.
        const pages = wanted ? (old?.pages.size ? [...old.pages.keys()] : [0]).filter((page) => !loaded?.asked.has(page)) : [];
        if (pages.length > 0) {
          const ticket = loaded?.ticket ?? this.refreshes.next(key);
          const answers = await Promise.all(pages.map((page) => this.ask(node, page)));
          if (!content.current) return false;
          waited = true;
          loaded = { ticket, asked: new Set([...(loaded?.asked ?? []), ...pages]), level: level(this.merged(loaded?.level, answers)) };
          fresh.set(key, loaded);
        }
        // A newer refresh of the level brings it, or has brought it.
        const now = loaded?.ticket.current ? loaded.level : this.levels.get(key);
        if (!now) continue;
        levels.set(key, now);
        for (const child of now.nodes) {
          if (child === undefined) continue;
          const below = this.key(key, child);
          if (this.levels.has(below) || this.open.has(below)) walk.push({ key: below, node: child });
        }
      }
      if (!waited && fresh.size > 0) this.levels = levels;
    }
    if (fresh.size === 0) return false;
    this.followLoaded();
    this.settle(false);
    return true;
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
    return this.find(key);
  }

  /** The selection and the focus keep to the rows that show: a row that is folded or filtered away or gone leaves them;
   *  the focus goes to the nearest row above it that shows, and the selection with it where nothing else is selected.
   *  Without `select` it does not: after the selected row was deleted, a second Delete must not mean another. */
  private settle(select = true) {
    // A row still loading shows too.
    const keys = this.rows.map((r) => r.key);
    const { size } = this.selection;
    this.selection.retain(keys);
    const there = new Set(keys);
    if (this.selected !== null && !there.has(this.selected)) {
      const above = this.path(this.selected)
        .slice(0, -1)
        .reverse()
        .find((key) => there.has(key));
      this.selected = above ?? null;
      if (select && above !== undefined && size > 0 && this.selection.size === 0) this.selection.only(above);
    }
    if (this.selection.focus !== null && !there.has(this.selection.focus)) this.selection.focus = this.selected;
  }

  /** Opens the rows `open` with every row above them, and every row above those of `reach`, as far as they are there,
   *  loading the pages that `places` names (a row without a place: wherever it is loaded). One depth opens after the
   *  other, at once each: the pages of a level load once and its nodes are looked through once, however many rows open
   *  in it. Returns the keys that are there. */
  private async openRows(open: string[], reach: string[], places: Record<string, number>): Promise<Set<string>> {
    const opening = new Set(open.flatMap((key) => this.path(key)));
    const depths: Set<string>[] = [];
    const add = (key: string, depth: number) => (depths[depth] ??= new Set()).add(key);
    for (const key of opening) add(key, key.split(SEP).length - 1);
    for (const key of reach) {
      const path = this.path(key);
      path.forEach(add);
      for (const above of path.slice(0, -1)) opening.add(above);
    }
    const there = new Map<string | null, N | null>([[null, null]]);
    for (const keys of depths) {
      const wanted = new Map<string, Wanted<N>>();
      const below = new Map<string | null, Set<string>>();
      for (const key of keys) {
        const parent = parentOf(key);
        const node = there.get(parent);
        if (node === undefined) continue;
        const siblings = below.get(parent);
        if (siblings) siblings.add(key);
        else below.set(parent, new Set([key]));
        const at = places[key] ?? -1;
        const page = Math.floor(at / PAGE);
        if (at >= 0 && this.levels.get(parent)?.pages.get(page) !== "loaded") wanted.set(`${parent ?? ""}${SEP}${page}`, { key: parent, node, page });
      }
      await this.loadPages([...wanted.values()]);
      const rows: { key: string; node: N }[] = [];
      for (const [parent, siblings] of below) {
        for (const node of this.levels.get(parent)?.nodes ?? []) {
          if (node === undefined) continue;
          const key = this.key(parent, node);
          if (!siblings.has(key)) continue;
          there.set(key, node);
          if (opening.has(key) && !this.open.has(key) && this.source.expandable(node)) rows.push({ key, node });
        }
      }
      if (rows.length === 0) continue;
      this.open = new Set([...this.open, ...rows.map((row) => row.key)]);
      await this.loadPages(rows.filter((row) => this.firstMissing(row.key)).map((row) => ({ ...row, page: 0 })));
    }
    return new Set([...there.keys()].filter((key) => key !== null));
  }

  /** The focus and the selection of a row that was loading go on to the row of the node now in its place. */
  private followLoaded() {
    const now = (key: string): string => {
      const skeleton = key.lastIndexOf(`${SEP}${SEP}`);
      if (skeleton < 0) return key;
      const parent = skeleton === 0 ? null : key.slice(0, skeleton);
      const node = this.levels.get(parent)?.nodes[Number(key.slice(skeleton + 2))];
      return node === undefined ? key : this.key(parent, node);
    };
    const { selection } = this;
    const at = (key: string | null) => (key === null ? null : now(key));
    this.selected = at(this.selected);
    selection.anchor = at(selection.anchor);
    selection.focus = at(selection.focus);
    const keys = selection.keys.map(now);
    if (keys.some((key, i) => key !== selection.keys[i])) selection.keys = [...new Set(keys)];
  }

  /** Where the row `key` is among its siblings, if its level knows; a skeleton row's key says it. `known` keeps the
   *  places of each level looked through, for asking about many rows. */
  private placeOf(key: string, known: Places = new Map()): number | null {
    const skeleton = key.lastIndexOf(`${SEP}${SEP}`);
    if (skeleton >= 0) return Number(key.slice(skeleton + 2));
    const parent = parentOf(key);
    let places = known.get(parent);
    if (places === undefined) {
      places = new Map();
      for (const [at, node] of (this.levels.get(parent)?.nodes ?? []).entries()) {
        if (node !== undefined) places.set(this.key(parent, node), at);
      }
      known.set(parent, places);
    }
    return places.get(key) ?? null;
  }

  /** The node at the path `key`. */
  private find(key: string): N | null {
    let parent: string | null = null;
    let found: N | null = null;
    for (const id of key.split(SEP)) {
      const nodes: (N | undefined)[] = this.levels.get(parent)?.nodes ?? [];
      found = nodes.find((n) => n !== undefined && this.source.id(n) === id) ?? null;
      if (!found) return null;
      parent = parent === null ? id : `${parent}${SEP}${id}`;
    }
    return found;
  }

  /** Whether the first page of the level `key` was not asked for, or could not load. */
  private firstMissing(key: string): boolean {
    const state = this.levels.get(key)?.pages.get(0);
    return state === undefined || state === "failed";
  }

  /** Loads page `page` of the children of the row `key` (of the top level for `null`) into the shown levels and says
   *  whether it did. A page that could not load is marked so: its row offers to try again. */
  private async page(key: string | null, node: N | null, page: number): Promise<boolean> {
    return (await this.loadPages([{ key, node, page }]))[0];
  }

  /** Loads the pages `wanted` and shows them at once; says of each whether it came. A page coming already for the
   *  same content is waited for, not asked for twice. */
  private async loadPages(wanted: Wanted<N>[]): Promise<boolean[]> {
    const id = ({ key, page }: Wanted<N>) => `${key ?? ""}${SEP}${page}`;
    const coming = wanted.map((want) => {
      const known = this.coming.get(id(want));
      return known && known.content.current && known.version === this.levels.get(want.key)?.version ? known.loaded : null;
    });
    const places = wanted.flatMap((_, i) => (coming[i] === null ? [i] : []));
    const asked = places.map((i) => wanted[i]);
    if (asked.length > 0) {
      const batch = this.loadBatch(asked);
      asked.forEach((want, at) => {
        const loaded = batch.then((came) => came[at]);
        coming[places[at]] = loaded;
        const level = this.levels.get(want.key);
        if (!level) return;
        this.coming.set(id(want), { content: this.content, version: level.version, loaded });
        void loaded.finally(() => {
          if (this.coming.get(id(want))?.loaded === loaded) this.coming.delete(id(want));
        });
      });
    }
    return Promise.all(coming.map((loaded) => loaded ?? false));
  }

  private async loadBatch(wanted: Wanted<N>[]): Promise<boolean[]> {
    const content = this.content;
    const versions = new Map<string | null, symbol>();
    let levels = new Map(this.levels);
    for (const { key, page } of wanted) {
      const before = levels.get(key) ?? level<N>();
      versions.set(key, before.version);
      levels.set(key, { ...before, pages: new Map([...before.pages, [page, "pending"]]) });
    }
    this.levels = levels;
    const answers = await this.askAll(wanted, content);
    levels = new Map(this.levels);
    const below: Wanted<N>[] = [];
    const came = wanted.map(({ key, page }, at) => {
      const answer = answers[at];
      const current = levels.get(key);
      const same = current?.version === versions.get(key);
      // A newer content or a refresh of this level came meanwhile: this answer is stale. Its mark goes, so the page is
      // asked for again where it is still wanted.
      if (!content.current || !current || !same) {
        if (current && same && current.pages.get(page) === "pending") levels.set(key, withMark(current, page, null));
        return false;
      }
      if (answer.nodes === null) {
        levels.set(key, withMark(current, page, "failed"));
        return false;
      }
      // Other pages of the level may have come meanwhile: they stay.
      levels.set(key, { ...this.merged(current, [answer]), version: current.version });
      if (key === null) this.ready = true;
      for (const child of answer.nodes) {
        const open = this.key(key, child);
        if (this.open.has(open) && !levels.get(open)?.pages.size && this.source.expandable(child)) below.push({ key: open, node: child, page: 0 });
      }
      return true;
    });
    this.levels = levels;
    this.followLoaded();
    if (below.length > 0) await this.loadPages(below);
    return came;
  }

  /** Asks the core for the pages `wanted`, a few at a time, while `content` is current: the rest has no answer. */
  private async askAll(wanted: Wanted<N>[], content: Ticket): Promise<Answer<N>[]> {
    const answers: Answer<N>[] = new Array(wanted.length);
    let next = 0;
    const ask = async () => {
      while (next < wanted.length && content.current) {
        const at = next++;
        answers[at] = await this.ask(wanted[at].node, wanted[at].page);
      }
    };
    await Promise.all(Array.from({ length: Math.min(ASKED_AT_ONCE, wanted.length) }, ask));
    return answers;
  }

  /** Asks the core for page `page` of the children of `node`. */
  private async ask(node: N | null, page: number): Promise<Answer<N>> {
    try {
      return { page, ...(await this.source.children(node, page * PAGE, PAGE)) };
    } catch {
      return { page, nodes: null, total: 0 };
    }
  }

  /** The pages `was` with `answers` in their places. The answers may be of different states of the model until the
   *  next refresh: pages of another total go, and a node that moved from one page to another is only where the later
   *  answer has it; the other place waits for that refresh. */
  private merged(was: Loaded<N> | undefined, answers: Answer<N>[]): Loaded<N> {
    const total = answers.findLast((answer) => answer.nodes !== null)?.total ?? was?.total ?? 0;
    const same = was?.total === total;
    const nodes = same ? [...was.nodes] : [];
    nodes.length = total;
    const pages = new Map(same ? was.pages : []);
    const places = new Map<string, number>();
    nodes.forEach((node, at) => node !== undefined && places.set(this.source.id(node), at));
    for (const answer of answers) {
      if (answer.nodes !== null && answer.total !== total) continue;
      pages.set(answer.page, answer.nodes === null ? "failed" : "loaded");
      answer.nodes?.forEach((child, i) => {
        const id = this.source.id(child);
        const at = answer.page * PAGE + i;
        const other = places.get(id);
        const there = other === undefined ? undefined : nodes[other];
        if (other !== undefined && there !== undefined && this.source.id(there) === id) nodes[other] = undefined;
        nodes[at] = child;
        places.set(id, at);
      });
    }
    return { total, nodes, pages };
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
