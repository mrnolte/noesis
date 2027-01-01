// Window persistence uses project-relative document paths and core-generated stable axiom keys,
// because DocIds and row keys last only for a session. Missing documents and axioms drop individually.

import {
  commands,
  type AxiomIdDto,
  type ClosedPart,
  type GroupsPart,
  type LayoutPart,
  type NodePart,
  type SavedTarget,
  type TabPart,
  type WindowPart,
} from "../api/bindings";
import { call } from "../api/core";
import { KIND_ORDER } from "../kinds";
import type { ToolLayout } from "../tools/layout.svelte";
import { folding, withIdentity, type Folding } from "../view/flatten";
import type { EditorNode } from "./groups.svelte";
import { everything, scopeFrom, scopeTo } from "./scope";
import { FOCUS, PROBLEM_GROUPINGS, type ClosedTab, type SavedState, type Tab, type TabKind, type TabTarget, type Workspace } from "./workspace.svelte";

/** What `target` shows, by names that hold across sessions; `null` for a document the project does not know. */
function savedTarget(ws: Workspace, target: TabTarget): SavedTarget | null {
  if (target.type === "entity") return { type: "Entity", iri: target.iri };
  if (target.type === "file") return { type: "File", path: target.path };
  const info = ws.infos().find((d) => d.id === target.doc);
  return info ? { type: "Ontology", path: info.key } : null;
}

/** The target `saved` names now; `null` for a document the project does not have any more. */
export function tabTarget(ws: Workspace, saved: SavedTarget): TabTarget | null {
  if (saved.type === "Entity") return { type: "entity", iri: saved.iri };
  if (saved.type === "File") return { type: "file", path: saved.path };
  const info = ws.infos().find((d) => d.key === saved.path);
  return info ? { type: "ontology", doc: info.id } : null;
}

const KINDS: TabKind[] = [...KIND_ORDER, "Ontology", "File"];

function kindOf(kind: string): TabKind | undefined {
  return KINDS.find((k) => k === kind);
}

/** Keys of rows whose axiom holds for a session only: rows, imports and nested annotations (`n:3:86:<mark>`). */
const ROW = /^(r|i|n):(\d+):(\d+)(.*)$/;

/** Converts session row keys to stable axiom keys: `r:3:86` ↔ `r|onto/a.ttl#3f…|`. Each project session has its
 *  own: the ids of axioms are those of its project. */
export class AxiomKeys {
  /** The stable key of each axiom (`doc:key`) asked for at `revision`: a stable key names the file of the axiom and
   *  its place among equal ones, which a change of the model can move while the axiom keeps its id. */
  private stable = new Map<string, string>();
  private revision = -1;

  /** The keys to keep for the row keys `keys` at the model's `revision`; a row whose axiom has no key any more
   *  drops. */
  async save(keys: Iterable<string>, revision: number): Promise<string[]> {
    if (revision !== this.revision) {
      this.stable.clear();
      this.revision = revision;
    }
    const asked = this.revision;
    const list = [...keys];
    const missing = new Map<string, AxiomIdDto>();
    for (const key of list) {
      const match = ROW.exec(key);
      const id = match ? `${match[2]}:${match[3]}` : null;
      if (match && id !== null && !this.stable.has(id)) missing.set(id, { doc: Number(match[2]), key: Number(match[3]) });
    }
    if (missing.size > 0) {
      const answer = await call(commands.axiomKeys([...missing.values()]));
      // A later call for a newer revision cleared the cache meanwhile: these keys are of the older one.
      if (this.revision !== asked) return this.save(list, this.revision);
      [...missing.keys()].forEach((id, i) => {
        const stable = answer[i];
        if (stable) this.stable.set(id, stable);
      });
    }
    return list.flatMap((key) => {
      const match = ROW.exec(key);
      if (!match) return [key];
      const stable = this.stable.get(`${match[2]}:${match[3]}`);
      return stable ? [`${match[1]}|${stable}|${match[4]}`] : [];
    });
  }

  /** The row keys of the kept `saved` now; one whose axiom the core does not find drops silently. */
  async load(saved: string[]): Promise<string[]> {
    const parsed = saved.map((entry) => {
      const first = entry.indexOf("|");
      const last = entry.lastIndexOf("|");
      return first > 0 && last > first ? { kind: entry.slice(0, first), key: entry.slice(first + 1, last), rest: entry.slice(last + 1) } : entry;
    });
    const wanted = [...new Set(parsed.flatMap((p) => (typeof p === "string" ? [] : [p.key])))];
    const found = new Map<string, AxiomIdDto>();
    if (wanted.length > 0) {
      const answer = await call(commands.findAxioms(wanted));
      wanted.forEach((key, i) => {
        const id = answer[i];
        if (!id) return;
        found.set(key, id);
      });
    }
    return parsed.flatMap((p) => {
      if (typeof p === "string") return [p];
      const id = found.get(p.key);
      return id ? [`${p.kind}:${id.doc}:${id.key}${p.rest}`] : [];
    });
  }
}

/** The tab `tab` to keep; `null` if what it shows has no name across sessions. */
async function tabPart(ws: Workspace, tab: Tab, keys: AxiomKeys): Promise<TabPart | null> {
  const target = savedTarget(ws, tab.target);
  if (!target) return null;
  const revision = ws.revision;
  // The names of rows of annotations hold for this window only.
  const known = (key: string) => withIdentity(key, (axiom, identity) => ws.session.fieldEdits.markOf(axiom, identity));
  const focus = tab.focus === null ? [] : await keys.save([known(tab.focus)], revision);
  return {
    id: tab.id,
    target,
    mode: tab.mode,
    preview: tab.preview,
    title: tab.title,
    kind: tab.kind,
    collapsed: [...tab.folding.collapsed],
    expanded: await keys.save([...tab.folding.expanded].map(known), revision),
    scroll_top: tab.scrollTop,
    focus: focus[0] ?? null,
  };
}

function nodePart(node: EditorNode): NodePart {
  return node.type === "group"
    ? { type: "Group", id: node.id }
    : { type: "Split", dir: node.dir, share: node.share, a: nodePart(node.a), b: nodePart(node.b) };
}

function editorNode(node: NodePart): EditorNode {
  return node.type === "Group"
    ? { type: "group", id: node.id }
    : { type: "split", dir: node.dir === "column" ? "column" : "row", share: node.share ?? 0.5, a: editorNode(node.a), b: editorNode(node.b) };
}

function layoutPart(layout: ToolLayout): LayoutPart {
  const kept = layout.snapshot();
  const windowAt: LayoutPart["window_at"] = {};
  for (const [id, at] of Object.entries(kept.windowAt)) windowAt[id] = { x: at.x, y: at.y, w: 0, h: 0 };
  return { tools: kept.tools, sizes: kept.sizes, floats: kept.floats, window_at: windowAt, restoring: kept.restoring, order: kept.order, held: kept.held };
}

function closedPart(ws: Workspace, closed: ClosedTab): ClosedPart | null {
  const target = savedTarget(ws, closed.target);
  return target
    ? { target, title: closed.title, kind: closed.kind, mode: closed.mode, group: closed.group, index: closed.index, pinned: closed.pinned }
    : null;
}

/** The trees of the tool windows: those that show as they are, the others as kept. */
function trees(ws: Workspace): WindowPart["trees"] {
  const out: WindowPart["trees"] = { ...ws.trees };
  for (const [id, model] of ws.treeModels) out[id] = model.snapshot();
  return out;
}

/** What the window `ws` shows, to keep; `layout` for a project window. `null` while there is nothing
 *  to keep (no project, still opening), also if the project went while its rows were asked for: what is left of it
 *  must not go to the next one. Running edits and unsaved text are not part of it. */
export async function windowPart(ws: Workspace, layout: ToolLayout | null): Promise<WindowPart | null> {
  const session = ws.session;
  const keys = session.axiomKeys;
  if (!ws.project || ws.opening) return null;
  const tabs: TabPart[] = [];
  for (const tab of ws.tabs) {
    const part = await tabPart(ws, tab, keys);
    if (part) tabs.push(part);
  }
  const groups = ws.editors.snapshot();
  const groupsPart: GroupsPart = {
    root: nodePart(groups.root),
    groups: groups.groups,
    focused: groups.focused,
    pinned: groups.pinned,
  };
  const focus = ws.focusTab ? await tabPart(ws, ws.focusTab, keys) : null;
  if (!session.alive || ws.opening) return null;
  return {
    layout: layout ? layoutPart(layout) : null,
    focus_mode: ws.focusMode,
    focus,
    pin_iri: ws.pinIri,
    problems: { collapsed: [...ws.problemsUi.collapsed], all_collapsed: allCollapsed(ws.problemsUi.allCollapsed), severities: [...ws.problemsUi.severities], foreground: ws.problemsUi.foreground, rules: ws.problemsUi.rules, grouping: ws.problemGrouping },
    taxonomy_scope: scopeTo(ws.taxonomyScope, ws.infos()),
    axiom_scope: scopeTo(ws.axiomScope, ws.infos()),
    tool_scopes: Object.fromEntries(Object.entries(ws.toolScopes).map(([id, setting]) => [id, scopeTo(setting, ws.infos())])),
    groups: groupsPart,
    tabs,
    closed: ws.closed.map((c) => closedPart(ws, c)).filter((c): c is ClosedPart => c !== null),
    trees: trees(ws),
    tab_scroll: { ...ws.tabScroll },
    columns: { ...ws.columns },
  };
}

/** The groupings of `record` that there are, each with a list of its own. */
function allCollapsed(record: { [grouping in string]?: string[] }): Workspace["problemsUi"]["allCollapsed"] {
  return Object.fromEntries(PROBLEM_GROUPINGS.flatMap((grouping) => (record[grouping] ? [[grouping, [...record[grouping]]]] : [])));
}

/** The numbers of `record` that are numbers. */
function numbers(record: { [key in string]: number | null } | undefined): Record<string, number> {
  const out: Record<string, number> = {};
  for (const [key, value] of Object.entries(record ?? {})) if (typeof value === "number") out[key] = value;
  return out;
}

/** The boxes of `record` with all their numbers. */
function boxes(record: LayoutPart["floats"]): Record<string, { x: number; y: number; w: number; h: number }> {
  const out: Record<string, { x: number; y: number; w: number; h: number }> = {};
  for (const [key, box] of Object.entries(record ?? {})) {
    if (typeof box.x === "number" && typeof box.y === "number" && typeof box.w === "number" && typeof box.h === "number") {
      out[key] = { x: box.x, y: box.y, w: box.w, h: box.h };
    }
  }
  return out;
}

/** The kept layout and look of a window, before its project opens: tool windows, pinned IRI line, trees,
 *  tab bars, and the titles of its tabs for the first picture. */
export function restoreLook(ws: Workspace, layout: ToolLayout | null, part: WindowPart) {
  if (layout && part.layout) {
    layout.restore({
      tools: part.layout.tools,
      sizes: numbers(part.layout.sizes),
      floats: boxes(part.layout.floats),
      windowAt: boxes(part.layout.window_at),
      restoring: part.layout.restoring,
      order: part.layout.order ?? [],
      held: part.layout.held,
    });
  }
  if (part.pin_iri !== null && part.pin_iri !== undefined) ws.pinIri = part.pin_iri;
  if (part.problems) {
    const known = ["Error", "Warning", "WeakWarning", "Info"];
    ws.problemsUi = {
      collapsed: part.problems.collapsed ?? [],
      allCollapsed: allCollapsed(part.problems.all_collapsed ?? {}),
      severities: (part.problems.severities ?? []).filter((s): s is "Error" | "Warning" | "WeakWarning" | "Info" => known.includes(s)),
      foreground: part.problems.foreground ?? false,
      rules: part.problems.rules ?? false,
    };
    ws.problemGrouping = PROBLEM_GROUPINGS.find((order) => order === part.problems?.grouping) ?? "file";
  }
  ws.trees = {};
  for (const [id, tree] of Object.entries(part.trees ?? {})) ws.trees[id] = { open: tree.open ?? [], selected: tree.selected ?? null, selection: tree.selection ?? [] };
  ws.tabScroll = numbers(part.tab_scroll);
  ws.columns = numbers(part.columns);
  const focused = part.groups?.groups?.find((g) => g.id === part.groups?.focused) ?? part.groups?.groups?.[0];
  const order = focused?.tabs ?? part.tabs?.map((t) => t.id) ?? [];
  const active = focused?.active ?? order[0];
  ws.restoringFocus = part.focus_mode ?? false;
  ws.restoring = order
    .map((id) => part.tabs?.find((t) => t.id === id))
    .filter((t): t is TabPart => t !== undefined)
    .map((t) => ({ title: t.title ?? "", kind: t.kind ?? "", active: t.id === active }));
}

/** A tab of the kept `saved`, or `null` if what it showed is gone. Built at once: what
 *  needs the core (the rows that were open and the focus, by their stable keys; whether a text file is still there)
 *  goes to `later`, which puts it into the tab `id` once it is known. */
function tabOfPart(ws: Workspace, saved: TabPart, keys: AxiomKeys, id: string, later: Promise<unknown>[]): Tab | null {
  const target = tabTarget(ws, saved.target);
  if (!target) return null;
  const tab = ws.newTab(target, saved.title || undefined, kindOf(saved.kind ?? ""));
  tab.id = id;
  tab.mode = saved.mode === "source" ? "source" : "editor";
  tab.preview = saved.preview ?? false;
  const kept: Folding = folding();
  kept.collapsed = new Set(saved.collapsed ?? [...kept.collapsed]);
  tab.folding = kept;
  tab.scrollTop = saved.scroll_top ?? 0;
  /** The tab as the workspace holds it now, if it is still this one: the same project and target under the id
   *  (closing it may free the id for another); its view follows changes made there. */
  const session = ws.session;
  const live = () => {
    const now = id === FOCUS ? ws.focusTab : ws.tab(id);
    return session.alive && now?.key === tab.key ? now : undefined;
  };
  // Check text files asynchronously so restoration can show the tabs immediately.
  if (target.type === "file") {
    later.push(
      session.texts.open(target.path, true).then((there) => {
        if (there || !live()) return;
        if (id === FOCUS) ws.focusTab = null;
        else ws.closeTab(id, false);
      }),
    );
  }
  const expanded = saved.expanded ?? [];
  if (expanded.length > 0) {
    later.push(
      keys.load(expanded).then((rows) => {
        const now = live();
        // A new folding object: the view of the tab folds again.
        if (now) now.folding = { ...now.folding, expanded: new Set([...now.folding.expanded, ...rows]) };
      }),
    );
  }
  if (saved.focus) {
    later.push(
      keys.load([saved.focus]).then(([focus]) => {
        const now = live();
        if (now && now.focus === null && focus !== undefined) now.focus = focus;
      }),
    );
  }
  return tab;
}

/** Builds tabs, groups, closed tabs and focus mode once the project is open, in the same step as the project,
 *  so only the content changes from skeleton to view. Resolves once the rows that were
 *  open and the focus are back. Returns whether there was something to build. */
export async function restoreTabs(ws: Workspace, part: WindowPart): Promise<boolean> {
  const keys = ws.session.axiomKeys;
  // The filters choose documents: only now, with the project open, are they known.
  ws.taxonomyScope = scopeFrom(part.taxonomy_scope, ws.infos()) ?? everything();
  ws.axiomScope = scopeFrom(part.axiom_scope, ws.infos()) ?? everything();
  ws.toolScopes = {};
  for (const [id, saved] of Object.entries(part.tool_scopes ?? {})) {
    const setting = scopeFrom(saved, ws.infos());
    if (setting) ws.toolScopes[id] = setting;
  }
  const tabs: Tab[] = [];
  const later: Promise<unknown>[] = [];
  for (const saved of part.tabs ?? []) {
    if (tabs.some((t) => t.id === saved.id) || saved.id === FOCUS) continue;
    const tab = tabOfPart(ws, saved, keys, saved.id, later);
    if (tab) tabs.push(tab);
  }
  ws.tabs = tabs;
  const ids = new Set(tabs.map((t) => t.id));
  if (part.groups) {
    ws.editors.restore(
      {
        root: editorNode(part.groups.root),
        groups: (part.groups.groups ?? []).map((g) => ({ id: g.id, tabs: g.tabs ?? [], active: g.active ?? null })),
        focused: part.groups.focused ?? "",
        pinned: part.groups.pinned ?? [],
      },
      ids,
    );
  }
  // Tabs omitted by restored groups go to the focused group.
  for (const tab of tabs) if (!ws.editors.groupOf(tab.id)) ws.editors.add(tab.id);
  ws.closed = (part.closed ?? []).flatMap((c) => {
    const target = tabTarget(ws, c.target);
    const kind = kindOf(c.kind ?? "");
    const mode = c.mode === "source" ? ("source" as const) : ("editor" as const);
    return target && kind ? [{ target, title: c.title ?? "", kind, mode, group: c.group ?? "", index: c.index ?? 0, pinned: c.pinned ?? false }] : [];
  });
  ws.focusMode = part.focus_mode ?? false;
  ws.focusTab = ws.focusMode && part.focus ? tabOfPart(ws, part.focus, keys, FOCUS, later) : null;
  await Promise.all(later.map((p) => p.catch(() => {})));
  return tabs.length > 0 || (part.focus_mode ?? false);
}

/** Polls for window-state changes because folding and scroll positions change without events. */
export class Persister {
  private last = "";
  private timer: ReturnType<typeof setInterval> | null = null;
  private busy = false;
  /** Whether the part is asked for again once the one under way went. */
  private again = false;
  private running: Promise<void> = Promise.resolve();

  constructor(
    private readonly ws: Workspace,
    private readonly collect: () => Promise<WindowPart | null>,
  ) {}

  /** Before `ws` closes, it sends what changed since the last tick. */
  start(every = 1000) {
    this.timer = setInterval(() => void (this.busy || this.flush()), every);
    this.ws.keepState = () => this.flush();
  }

  stop() {
    this.ws.keepState = null;
    if (this.timer) clearInterval(this.timer);
    this.timer = null;
  }

  /** Sends the part as it is now if it changed; after the one under way. */
  flush(): Promise<void> {
    if (this.busy) {
      this.again = true;
      return this.running;
    }
    this.busy = true;
    this.running = this.sendAll();
    return this.running;
  }

  private async sendAll() {
    do {
      this.again = false;
      await this.send();
    } while (this.again);
    this.busy = false;
  }

  private async send() {
    try {
      const part = await this.collect();
      if (!part) return;
      const text = JSON.stringify(part);
      if (text === this.last) return;
      await commands.setWorkspacePart(part);
      this.last = text;
    } catch {
      // Collection and transport failures must not interrupt the polling timer.
    }
  }
}

/** How the project window keeps its UI state: the layout as it was before its project opens, the tabs once the
 *  documents are known. */
export function keptState(ws: Workspace, layout: ToolLayout): SavedState {
  let kept: WindowPart | null = null;
  // Whether what is kept for the project that opens was read, also if there is nothing.
  let ahead = false;
  return {
    before: async (opening) => {
      if (opening !== null) ahead = false;
      const read = await commands.workspaceState(opening);
      // The state the app holds is the one it writes, so it wins over the one read before the project opened. If it
      // holds none, it writes none, and what shows already stays.
      if (opening === null && ahead && (read === null || JSON.stringify(read) === JSON.stringify(kept))) return;
      kept = read;
      ahead = opening !== null;
      // Without a kept layout, as in a new window.
      if (kept) restoreLook(ws, layout, kept);
      else ws.trees = {};
      if (!kept?.layout) layout.restoreDefault();
    },
    after: async () => {
      const part = kept;
      kept = null;
      ahead = false;
      const restored = part ? await restoreTabs(ws, part) : false;
      // The editor windows of last time open where they were.
      void commands.restoreWindows().catch(() => {});
      return restored;
    },
  };
}
