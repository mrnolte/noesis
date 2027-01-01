<!--
  Project and file diagnostics are paged near the viewport; view diagnostics for foreground tabs are fetched together
  in pill order. Text tabs reuse their file group. Additional locations appear beneath each diagnostic. Collapsed
  groups and severities belong to the workspace UI state. In another order than by file, and for the problems of a pill,
  the core gives the groups with the ids of their problems, which are looked up near the viewport too.
-->
<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import {
    commands,
    type Diagnostic,
    type ListedGroup,
    type Location,
    type ProblemFilterPart,
    type ProblemGroupKey,
    type ProblemSource,
    type ProblemSummary,
    type Severity,
    type SeverityCounts,
    type ViewRef, type Message as MessageText } from "../api/bindings";
  import { call, messageOf, newer } from "../api/core";
  import { untilGoingOn } from "../async/goingon.svelte";
  import { Requests, type Ticket } from "../async/requests";
  import { entityScope, everything, filters, scopeLabel, scopeMenu } from "../shell/scope";
  import { icons } from "../icons";
  import { SEVERITY_ICON, severityName } from "../problems/severity";
  import { placesOf, rowId, treeItem } from "../list/treeitem";
  import VirtualList from "../list/VirtualList.svelte";
  import { msg, oneOf, searchOf, t, worded } from "../i18n/i18n.svelte";
  import { bulbOf } from "../problems/bulb";
  import FixBulb from "../problems/FixBulb.svelte";
  import { irisInProblems, withNames } from "../names.svelte";
  import Message from "../problems/Message.svelte";
  import { openLocation } from "../problems/navigate";
  import { alsoAt, furtherPlaces, linesOfAlike, placeOf } from "../problems/place";
  import { problemMenu } from "../actions/problem";
  import { NO_PROBLEM_SELECTED, PROBLEM_GONE, applyFirstFixOf, problemsNow } from "../problems/quickfix";
  import type { Place } from "../actions/context";
  import ContextMenu, { menuAt, type OpenMenu } from "../shell/ContextMenu.svelte";
  import type { MenuEntry } from "../shell/menu";
  import Popup from "../shell/Popup.svelte";
  import { PROBLEM_GROUPINGS, type ProblemGrouping, type Tab, type Workspace } from "../shell/workspace.svelte";
  import type { ToolLayout } from "./layout.svelte";
  import { problemFoundBy } from "./foundby";
  import FoundBy from "./FoundBy.svelte";
  import Hit from "./Hit.svelte";
  import ListNote from "./ListNote.svelte";
  import ToolWindow from "./ToolWindow.svelte";
  import ProgressBar from "../shell/ProgressBar.svelte";
  import { TREE_ROW } from "../view/skeleton";
  import { treeKey } from "./treekeys";

  let { ws, layout }: { ws: Workspace; layout: ToolLayout } = $props();

  /** How many problems one page holds. */
  const PAGE = 200;
  const SEVERITIES: { severity: Severity; label: MessageText }[] = [
    { severity: "Error", label: msg("problems-errors") },
    { severity: "Warning", label: msg("problems-warnings") },
    { severity: "WeakWarning", label: msg("problems-weak-warnings") },
    { severity: "Info", label: msg("problems-information") },
  ];

  /** The severities in the counts of a group. */
  const COUNT_OF: Record<Severity, keyof SeverityCounts> = { Error: "error", Warning: "warning", WeakWarning: "weak_warning", Info: "info" };

  /** A group of the tree: of the project or a file (paged by the core), of a tab in the foreground (all there), or one
   *  the core lists by the ids of its problems. */
  type Group = {
    key: ProblemGroupKey | { type: "Tab"; tab: string };
    title: string;
    counts: SeverityCounts;
    /** The problems of a tab's view, all at once. */
    items?: Diagnostic[];
    /** The ids of its problems, which are looked up as they come into sight. */
    ids?: string[];
  };
  type Row =
    | { type: "group"; key: string; group: Group; open: boolean; total: number }
    | { type: "problem"; key: string; d: Diagnostic; group: Group; index: number; stale: boolean; line: string }
    | { type: "also"; key: string; d: Diagnostic; at: Location }
    /** One on its way; `id` if it is known which. */
    | { type: "pending"; key: string; group: Group; index: number; id?: string };

  /** The groups and counts the core gave, and the question (`query`) they answer. */
  type Summary = { revision: number; stand: number; partial: boolean; positioned: boolean; failed: ProblemSummary["failed"]; groups: Group[]; query: string };
  let summary = $state.raw<Summary | null>(null);
  /** The state of the last answer of the core; ahead of `summary` while the pages in sight are on their way. */
  let latest = $state.raw("");
  /** Why asking the core failed, while no answer is there. */
  let loadError = $state.raw<MessageText | null>(null);
  /** The pages loaded, by group and page number, with what they answer: the question and the state of the summary.
   *  A page of another question is no answer to this one and does not show; one of an older state shows until the
   *  new one comes. */
  type Pages = Map<string, { query: string; state: string; items: Diagnostic[] }>;
  let pages = $state.raw<Pages>(new Map());
  /** The problems looked up by id, with the state they were asked in; one of an older state shows until it comes anew. */
  type Known = Map<string, { state: string; d: Diagnostic }>;
  let known = $state.raw<Known>(new Map());
  let selected = $state<string | null>(null);
  let list: VirtualList<Row> | undefined = $state();
  let menu: OpenMenu | null = $state(null);
  /** What was last asked for each page (question and state): each page is asked once per state, and only the answer
   *  to the last question for it counts. */
  const asked = new Map<string, string>();
  let timer: ReturnType<typeof setTimeout> | null = null;

  /** Which ontologies' files the window lists: its own filter or the global one (as the trees). */
  const setting = $derived(ws.treeScope("problems"));
  /** The text of the search line (Ctrl+F), as last given to the core. */
  let search = $state("");
  /** The text in the search line, before the core is asked. */
  let typed = $state("");
  let searchTimer: ReturnType<typeof setTimeout> | null = null;
  function onsearch(text: string) {
    typed = text;
    if (text) ws.pillFilter = null;
    if (searchTimer !== null) clearTimeout(searchTimer);
    // Typing goes on: the core is asked once it pauses; cleared at once.
    searchTimer = setTimeout(
      () => {
        searchTimer = null;
        search = text.trim();
      },
      text.trim() === "" ? 0 : 150,
    );
  }
  const filter = $derived({ severities: ws.problemsUi.severities, scope: entityScope(setting, ws.current), ...searchOf(search) });
  /** The pill whose problems the window lists alone: the other filters wait until the user removes it. */
  const pill = $derived(ws.pillFilter);
  // What was searched before does not hold for them, and a text that nobody sees must not filter after them.
  $effect(() => {
    if (pill) untrack(() => onsearch(""));
  });
  /** Whether only the problems of the tabs in the foreground show. */
  const byTabs = $derived(ws.problemsUi.foreground && pill === null);
  /** What the list is narrowed to, another one each time it is: a pill, or the tabs in the foreground; `null`: neither. */
  const narrowed = $derived<object | null>(pill ?? (byTabs ? {} : null));
  /** The question the window asks the core now. */
  const query = $derived(JSON.stringify(filter));
  const scopeEntries = $derived(
    scopeMenu(
      t("problems-choose-files"),
      setting,
      (next) => ws.setToolScope("problems", next),
      () => ws.chooseOntologies(t("problems-choose-files"), () => ws.treeScope("problems"), (next) => ws.setToolScope("problems", next)),
      ws.infos().length === 0,
    ),
  );
  /** Why the other filters are off, while they are. */
  const instead = $derived(pill === null ? undefined : t("problems-not-with-pill", { name: pill.title }));
  /** The choice of files, as a submenu, whose title the heading of the choices would repeat. */
  const files = $derived<MenuEntry[]>([
    { kind: "submenu", label: t("problems-choose-files"), items: scopeEntries.slice(1), disabled: pill !== null, title: instead },
  ]);
  const keyOf = (key: Group["key"]): string => (key.type === "Project" ? "project" : key.type === "Tab" ? `tab:${key.tab}` : key.path);
  const total = (g: Group) => g.counts.error + g.counts.warning + g.counts.weak_warning + g.counts.info;

  /** The tabs in the foreground: the active tab of each editor group, or what the focus mode shows. */
  const foreground = $derived.by((): Tab[] => {
    if (ws.focusMode) return ws.focusTab ? [ws.focusTab] : [];
    return ws.editors.groups.flatMap((g) => {
      const tab = g.active === null ? undefined : ws.tab(g.active);
      return tab ? [tab] : [];
    });
  });
  /** The view a tab shows, whose problems it counts; `null` for a text (its file's problems). */
  function viewOf(tab: Tab): ViewRef | null {
    if (tab.target.type === "entity") return { type: "Entity", iri: tab.target.iri };
    if (tab.target.type === "ontology" && tab.mode === "editor") return { type: "Ontology", doc: tab.target.doc };
    return null;
  }
  /** The group of the file a text tab shows: by document, else the one the core finds for its path. */
  async function fileGroup(tab: Tab): Promise<Group | undefined> {
    const target = tab.target;
    if (target.type === "ontology") return summary?.groups.find((g) => g.key.type === "File" && g.key.doc === target.doc);
    if (target.type !== "file") return undefined;
    const key = await call(commands.problemGroupOf(target.path));
    return key === null ? undefined : summary?.groups.find((g) => keyOf(g.key) === keyOf(key));
  }
  /** The groups of the tabs in the foreground, as last asked. */
  let tabGroups = $state.raw<Group[]>([]);
  /** Whether `tabGroups` holds what the tabs in the foreground have, by the latest summary. */
  let tabsReady = $state.raw(false);
  const tabLoads = new Requests();
  async function loadTabs() {
    const ticket = tabLoads.next();
    tabsReady = false;
    const out: Group[] = [];
    for (const tab of foreground) {
      const view = viewOf(tab);
      if (view === null) {
        // A text: the group of its file, paged like the others, named after the tab.
        const file = await fileGroup(tab).catch(() => undefined);
        if (file && !out.some((g) => keyOf(g.key) === keyOf(file.key))) out.push({ ...file, title: tab.title });
        continue;
      }
      try {
        // What the pills count, once per problem, in the order of the view; the core filters and searches it as it
        // does the groups of the files.
        const group = await call(commands.viewProblemGroup(view, untrack(() => filter)));
        out.push({ key: { type: "Tab", tab: tab.id }, title: tab.title, counts: group.counts, items: group.items });
      } catch {
        // The view is gone or not there yet: its group comes with the next answer.
      }
    }
    if (!ticket.current) return;
    tabGroups = out;
    tabsReady = true;
  }
  /** The state of the lists the summary is of, and the question it answers. Of their own: the same groups at a new
   *  revision must not build the rows anew. */
  const stand = $derived(summary?.stand);
  const answered = $derived(summary?.query ?? null);

  /** The groups the core lists by ids, with what they were asked for; `listed` is `null` if it failed to. */
  type Asked = { order: ProblemGrouping; pill: typeof pill; source: Group[]; stand: number | undefined; query: string | null };
  /** `made`: what the core calls `listed`, so that it need not send the same groups again. */
  type Grouped = Asked & { listed: ListedGroup[] | null; made: number | null };
  /** The last ones: they show until those of the next state are there. */
  let grouped = $state.raw<Grouped | null>(null);
  /** The key of the one group of a pill's problems. */
  const PILL = "pill";
  /** How often the names of entities changed. */
  let renamed = $state(0);

  /** The groups of the files or of the tabs in the foreground; a pill has none of them. */
  const NONE: Group[] = [];
  const sourceGroups = $derived<Group[]>(pill ? NONE : byTabs ? tabGroups : (summary?.groups ?? NONE));
  /** Whether the core lists the groups by ids: the file tree of all problems is paged by group instead. */
  const listing = $derived(pill !== null || ws.problemGrouping !== "file");
  /** The listed groups that may show: those of another pill do not. */
  const mayShow = $derived(listing && grouped !== null && (pill === null || grouped.pill === pill) ? grouped : null);
  // Of their own: the same groups of another state do not build the rows anew.
  const lists = $derived(mayShow?.listed ?? null);
  const pillTitle = $derived(mayShow?.pill?.title ?? "");
  const listed = $derived(groupsBy(lists, pillTitle));
  const groups = $derived(listed ?? sourceGroups);
  /** Whether `groups` is of the lists and in the order asked for now, not kept from before. */
  const settled = $derived(
    !listing ||
      (grouped !== null &&
        grouped.order === ws.problemGrouping &&
        grouped.pill === pill &&
        grouped.source === sourceGroups &&
        grouped.stand === stand &&
        grouped.query === answered),
  );

  /** The groups of `listed` as they show, one of a pill with its `title`; the others have theirs in the language of now. */
  function groupsBy(listed: ListedGroup[] | null, pillTitle: string): Group[] | null {
    return (
      listed?.map(({ key, entity, counts, ids }) => {
        const [tab, title] =
          key.type === "All"
            ? [PILL, pillTitle]
            : key.type === "Severity"
              ? [`severity:${key.severity}`, worded(SEVERITIES.find(({ severity }) => severity === key.severity)!.label)]
              : [`entity:${key.iri ?? ""}`, key.iri === null ? t("problems-no-entity") : (entity ?? key.iri)];
        return { key: { type: "Tab", tab }, title, counts, ids };
      }) ?? null
    );
  }

  /** What the groups are made of: what a pill counted, else what the filter lets through, in the foreground tabs or
   *  everywhere. */
  function sourcesOf(now: Asked): ProblemSource[] {
    if (now.pill) return [{ type: "Ids", ids: now.pill.ids }];
    if (!byTabs) return [{ type: "All" }];
    return now.source.flatMap(({ key, items }): ProblemSource[] =>
      items ? [{ type: "Ids", ids: items.map((d) => d.id) }] : key.type === "Tab" ? [] : [{ type: "Group", key }],
    );
  }

  $effect(() => {
    const now = { order: ws.problemGrouping, pill, source: sourceGroups, stand, query: answered };
    if (now.order === "entity") void renamed;
    if (!listing) {
      grouped = null;
      return;
    }
    if (pill === null && (stand === undefined || answered === null)) return;
    let live = true;
    void untrack(() => regroup(now, () => live)).catch((err) => {
      if (!live) return;
      // What was found before stays; without anything the filter of the pill would hide everything.
      if (now.pill && grouped?.pill !== now.pill) return void (ws.pillFilter = null);
      ws.report(err);
      grouped = { ...now, listed: grouped?.listed ?? null, made: grouped?.made ?? null };
    });
    return () => {
      live = false;
    };
  });

  const ORDER = { file: "Given", severity: "Severity", entity: "Entity" } as const;
  /** Asks for the groups of `now`. They show together with the problems in sight: the rows there stay until then. */
  async function regroup(now: Asked, live: () => boolean) {
    const before = grouped?.listed ? grouped : null;
    const got = await call(commands.problemGroups(now.pill ? { severities: [] } : JSON.parse(now.query ?? "{}"), sourcesOf(now), ORDER[now.order], before?.made ?? null));
    // No answer at all: a window without a core behind it.
    if (!live() || got === null) return;
    const of = now.stand === undefined ? undefined : got.stand;
    const made: Grouped = { ...now, stand: of, listed: got.groups ?? before?.listed ?? [], made: got.made };
    // Only names were looked at, and they are as before: the rows stay, `fill` has what they lack.
    if (got.groups === null && before?.stand === of && before?.query === now.query) {
      grouped = made;
      return;
    }
    const found = await lookedUp(groupsBy(made.listed, now.pill?.title ?? "") ?? [], live);
    if (!live()) return;
    // What was scrolled past is dropped once it is much.
    const kept = known.size + found.size > 10 * PAGE ? new Map() : known;
    known = new Map([...kept, ...found]);
    grouped = made;
    // The core has other lists by now: once the summary is of them too, the groups are asked for again.
    if (now.stand !== undefined && got.stand !== now.stand) later();
  }

  /** The problems of the rows in sight once `next` shows, as they are now; one that cannot be had is left to `fill`. */
  async function lookedUp(next: Group[], live: () => boolean): Promise<Known> {
    const out: Known = new Map();
    const tried = new Set<string>();
    // Further places of the problems shift the rows: those that came can bring others into sight.
    for (;;) {
      const state = latest;
      const have: Known = new Map([...known, ...out]);
      const rows = rowsOf(next, pages, have, answered, state);
      const start = Math.min(sight.start, Math.max(0, rows.length - (sight.end - sight.start)));
      const wanted = unknown(rows, start, sight.end, have, state).filter((id) => !tried.has(id));
      if (wanted.length === 0) return out;
      wanted.forEach((id) => tried.add(id));
      const items = await withNames(call(commands.diagnosticsById(wanted)), irisInProblems).catch(() => []);
      if (!live()) return out;
      for (const d of items ?? []) out.set(d.id, { state, d });
    }
  }

  const count = $derived(groups.reduce((n, g) => n + total(g), 0));
  /** The check of the project while it runs: its fraction, `null` if it cannot tell yet. */
  const checking = $derived(ws.tasks.find((t) => t.title.id === "task-check-problems") ?? null);
  const busy = $derived(summary === null || (summary.partial && !summary.failed) || checking !== null);

  /** Only the answer to the last question counts. */
  const loads = new Requests();
  /** The question being answered, and whether it came up again meanwhile. */
  let loading: string | null = null;
  let again = false;
  /** The question asked last, and whether it changed since the last answer. */
  let last: string | null = null;
  let turned = false;

  /** Asks the core for the groups. The same question during its answer is asked once more after it: the answers come
   *  in order, and a run of changes does not keep the list from ever showing one. */
  async function load() {
    const asks = untrack(() => query);
    if (loading === asks) {
      again = true;
      return;
    }
    loading = asks;
    again = false;
    if (last !== asks) turned = true;
    last = asks;
    const ticket = loads.next();
    await answer(asks, ticket);
    if (!ticket.current) return;
    loading = null;
    if (again) void load();
  }

  async function answer(asks: string, ticket: Ticket) {
    try {
      const next = await call(commands.problemSummary(JSON.parse(asks)));
      // No answer at all (a window without a core behind it) changes nothing.
      if (!ticket.current || next === null || !newer<{ revision: number }>(summary, next)) return;
      // Nothing new: the rows stay as they are, no redraw.
      if (
        summary !== null &&
        summary.query === asks &&
        summary.stand === next.stand &&
        summary.partial === next.partial &&
        summary.positioned === next.positioned &&
        JSON.stringify(summary.failed) === JSON.stringify(next.failed) &&
        JSON.stringify(summary.groups) === JSON.stringify(next.groups)
      ) {
        summary = { ...summary, revision: next.revision };
        latest = stateOf(summary);
        // The list may have moved while another question was on its way, which came to nothing. Only then: a page of
        // other lists asks for the summary again, and filling after each answer would go round without end.
        if (turned) queueMicrotask(() => fill(sight.start, sight.end));
      } else {
        // The new groups and the rows in sight show together: with the groups alone, rows the change has nothing to do
        // with would go and come back. The first answer shows at once, there is nothing to keep.
        const made: Summary = { ...next, query: asks };
        latest = stateOf(made);
        const filled = summary === null || listing ? pages : await pagesFor(made, ticket);
        if (!ticket.current) return;
        pages = filled;
        // What was asked for the list before does not count for this one: pages it dropped can be asked for again.
        asked.clear();
        for (const [id, page] of filled) if (page.state === latest) asked.set(id, `${asks}#${latest}`);
        if (ws.problemsUi.foreground) {
          tabGroups = groupsOf(made);
          tabsReady = false;
        }
        summary = made;
      }
      turned = false;
      loadError = null;
      // The views of the tabs may have changed with any answer: they are asked again.
      if (ws.problemsUi.foreground) queueMicrotask(() => void loadTabs());
    } catch (err) {
      if (!ticket.current) return;
      // The project is not there yet (a window opening another one): ask again until it answers; what it says shows.
      loadError = messageOf(err);
      if (summary === null) later(1000);
    }
  }

  /** The groups the list has with `made`: with the foreground filter, those of the tabs, their files as `made` has them. */
  function groupsOf(made: Summary): Group[] {
    if (!ws.problemsUi.foreground) return made.groups;
    return tabGroups.flatMap((g) => {
      if (g.items) return [g];
      const file = made.groups.find((other) => keyOf(other.key) === keyOf(g.key));
      return file ? [{ ...file, title: g.title }] : [];
    });
  }

  /** The pages for the rows in sight once `made` shows, with those there that still answer its question. A page that
   *  fails or is of other lists is left to `fill`. */
  async function pagesFor(made: Summary, ticket: Ticket): Promise<Pages> {
    const state = stateOf(made);
    const out: Pages = new Map([...pages].filter(([, page]) => page.query === made.query));
    const tried = new Set<string>();
    // Further places of the problems shift the rows: the pages that came can bring others into sight.
    for (;;) {
      const next = rowsOf(groupsOf(made), out, known, made.query, state);
      const start = Math.min(sight.start, Math.max(0, next.length - (sight.end - sight.start)));
      const wanted = missing(next, start, sight.end).filter(({ id }) => !tried.has(id));
      if (wanted.length === 0) return out;
      await Promise.all(
        wanted.map(async ({ id, key, page }) => {
          tried.add(id);
          const got = await withNames(call(commands.problemPage(key, JSON.parse(made.query), page * PAGE, PAGE)), ({ items }) => irisInProblems(items)).catch(() => null);
          if (got === null || !ticket.current) return;
          if (got.stand !== made.stand) {
            again = true;
            return;
          }
          out.set(id, { query: made.query, state, items: got.items });
        }),
      );
      if (!ticket.current) return out;
    }
  }

  function later(delay = 150) {
    if (timer !== null) clearTimeout(timer);
    timer = setTimeout(() => {
      timer = null;
      void load();
    }, delay);
  }

  onMount(() => {
    void load();
    const stop = ws.onDiagnostics(() => later());
    // Source texts mapped after opening end with a model event; the problems of their syntax come with it.
    const stopModel = ws.subscribe(() => later());
    // The search finds entities by their names: other names can find other problems.
    const otherNames = () => {
      renamed++;
      if (filter.text !== null) later();
    };
    const stopNames = ws.onNames(otherNames);
    // Names that entities share are told apart from now on.
    const stopIndex = ws.onIndexReady(otherNames);
    return () => {
      stop();
      stopModel();
      stopNames();
      stopIndex();
      if (timer !== null) clearTimeout(timer);
      if (searchTimer !== null) clearTimeout(searchTimer);
      loads.end();
      tabLoads.end();
      goals.end();
      menus.end();
    };
  });

  // The filter changed: the groups and their counts come anew.
  $effect(() => {
    void JSON.stringify(filter);
    void load();
  });

  // Another tab came to the foreground, or the filter was switched on: its problems come.
  $effect(() => {
    if (!ws.problemsUi.foreground) return;
    void foreground.map((t) => `${t.id} ${t.key} ${t.mode}`).join("|");
    void JSON.stringify(filter);
    untrack(() => void loadTabs());
  });

  /** The grouping the group `id` ({@link keyOf}) is of; that of a pill counts as one by file. */
  const groupingOf = (id: string): ProblemGrouping => (id.startsWith("tab:entity:") ? "entity" : id.startsWith("tab:severity:") ? "severity" : "file");
  type Folding = Pick<Workspace["problemsUi"], "collapsed" | "allCollapsed">;
  const UNFOLDED: Folding = { collapsed: [], allCollapsed: {} };
  /** What the user closed in a narrowed list: it ends with that and is not saved. */
  let foldedIn = $state.raw<(Folding & { list: object }) | null>(null);
  /** What is closed in the list that shows. A pill has a folding of its own; the groups of the tabs in the foreground
   *  close one by one as they do elsewhere, and only all at once for themselves. */
  const folding = $derived.by((): Folding => {
    if (narrowed === null) return ws.problemsUi;
    const own = foldedIn?.list === narrowed ? foldedIn : UNFOLDED;
    return pill ? own : { collapsed: ws.problemsUi.collapsed, allCollapsed: own.allCollapsed };
  });
  function fold({ collapsed, allCollapsed }: Folding) {
    if (narrowed !== null) foldedIn = { list: narrowed, collapsed, allCollapsed };
    if (pill) return;
    ws.problemsUi.collapsed = collapsed;
    if (narrowed === null) ws.problemsUi.allCollapsed = allCollapsed;
  }

  /** Whether the user closed the group `id`: by itself, or with all of its grouping and did not open it again. */
  const closed = $derived.by(() => {
    const each = new Set(folding.collapsed);
    const but = new Map(Object.entries(folding.allCollapsed).map(([grouping, open]) => [grouping, new Set(open)]));
    return (id: string) => {
      const open = but.get(groupingOf(id));
      return open ? !open.has(id) : each.has(id);
    };
  });

  // The keys of the rows. A problem can be in more than one group (two views in the foreground show it): every key
  // names its group.
  const rowKey = {
    group: (group: string) => `g:${group}`,
    pending: (group: string, index: number) => `x:${group}:${index}`,
    problem: (group: string, id: string) => `p:${group}:${id}`,
    also: (group: string, d: Diagnostic, place: number) => `a:${group}:${d.id}:${place}`,
  };

  /** The rows of `groups` as `pages` and `known` fill them; what is of another state than `state` is stale. */
  function rowsOf(groups: Group[], pages: Pages, known: Known, query: string | null, state: string): Row[] {
    const out: Row[] = [];
    const isClosed = closed;
    for (const group of groups) {
      const id = keyOf(group.key);
      const open = !isClosed(id);
      out.push({ type: "group", key: rowKey.group(id), group, open, total: total(group) });
      if (!open) continue;
      // Pages of two states can both have a problem that moved over their border: it shows once, the place of the
      // other waits for its page.
      const shown = new Set<string>();
      const problems: Extract<Row, { type: "problem" }>[] = [];
      for (let i = 0; i < total(group); i++) {
        const of = group.ids?.[i];
        const page = group.items || group.ids ? undefined : pages.get(`${id}:${Math.floor(i / PAGE)}`);
        const answers = of !== undefined ? known.get(of) : page !== undefined && page.query === query ? page : undefined;
        const d = group.items ? group.items[i] : answers && ("d" in answers ? answers.d : answers.items[i % PAGE]);
        const stale = answers !== undefined && answers.state !== state;
        if (!d || shown.has(d.id)) {
          out.push({ type: "pending", key: of === undefined ? rowKey.pending(id, i) : rowKey.problem(id, of), group, index: i, id: of });
          continue;
        }
        shown.add(d.id);
        const row = { type: "problem" as const, key: rowKey.problem(id, d.id), d, group, index: i, stale, line: "" };
        problems.push(row);
        out.push(row);
        for (const [j, at] of furtherPlaces(d.locations).entries()) out.push({ type: "also", key: rowKey.also(id, d, j), d, at });
      }
      const lines = linesOfAlike(problems.map((row) => row.d));
      for (const row of problems) row.line = lines.get(row.d.id) ?? "";
    }
    return out;
  }
  const rows = $derived(rowsOf(groups, pages, known, answered, latest));

  /** The problem of the selected row, to know it again in another group. */
  let selectedProblem: string | null = null;
  let orderShown = untrack(() => ws.problemGrouping);
  // The selected problem went to another group (its severity changed, or the user chose another order): the selection goes
  // with it. After another choice of the user it comes into sight; a new state of the lists leaves them where they are.
  $effect(() => {
    const at = selected;
    const shown = rows;
    const order = settled ? ws.problemGrouping : orderShown;
    const problem = (row: Row) => (row.type === "problem" ? row.d.id : row.type === "pending" ? row.id : undefined);
    const there = shown.find((row) => row.key === at);
    if (there || !at?.startsWith("p:")) {
      selectedProblem = (there && problem(there)) ?? null;
      orderShown = order;
      return;
    }
    const moved = selectedProblem === null ? undefined : shown.find((row) => problem(row) === selectedProblem);
    if (!moved) return;
    selected = moved.key;
    if (order !== orderShown) void tick().then(() => show(moved.key));
    orderShown = order;
  });

  // A row selected while it was loading: once its problem is there, that is the selected row.
  $effect(() => {
    const at = selected;
    if (at === null || !at.startsWith("x:")) return;
    const row = rows.find((r) => r.type === "problem" && rowKey.pending(keyOf(r.group.key), r.index) === at);
    if (row) selected = row.key;
  });

  /** The problems an editor asked for, until the list goes to one of them. */
  let goal = $state.raw<{ ids: string[]; root: string | null } | null>(null);
  /** The one of them the list has, by the latest answer: its group and its index there. */
  let target = $state.raw<{ id: string; group: string; index: number } | null>(null);
  /** Why the list does not show what was asked for. */
  let missed = $state.raw<string | null>(null);
  const goals = new Requests();

  /** What was asked for is found, missing, or no longer wanted: the user went on. */
  function drop() {
    goals.drop();
    goal = null;
    target = null;
    missed = null;
  }

  $effect(() => {
    if (ws.problemGoal === null) return;
    untrack(drop);
    goal = ws.problemGoal;
    ws.problemGoal = null;
  });
  // What was said holds for these lists only.
  $effect(() => {
    void query;
    void ws.problemsUi.foreground;
    void stand;
    void ws.project?.root;
    missed = null;
  });
  // Looked for again whenever the list changes, until it is found or known to be missing; not in groups that are about
  // to be replaced.
  $effect(() => {
    if (goal !== null && settled) seek(goal, summary, groups, query, tabsReady);
  });

  function seek(wanted: NonNullable<typeof goal>, now: Summary | null, groups: Group[], query: string, ready: boolean) {
    const ticket = goals.next();
    target = null;
    if (wanted.root !== (ws.project?.root ?? null)) return drop();
    if (now === null || now.query !== query) return;
    // The groups of tabs that are views and those listed by ids name all their problems.
    for (const id of wanted.ids) {
      for (const group of groups) {
        const index = group.items?.findIndex((d) => d.id === id) ?? group.ids?.indexOf(id) ?? -1;
        if (index >= 0) return aim(group, index, id);
      }
    }
    const miss = (parts: string[]) => {
      drop();
      missed = t("problems-hidden-by", { parts: parts.join(", ") });
    };
    void call(commands.problemSpot(wanted.ids, JSON.parse(now.query))).then(
      (answer) => {
        // No answer at all: a window without a core behind it.
        if (answer === null || !ticket.current || goal !== wanted || wanted.root !== (ws.project?.root ?? null)) return;
        const { stand, spot } = answer;
        // Of other lists than those shown: the new ones come first.
        if (stand !== now.stand) return void load();
        if (spot.type === "Listed") {
          const group = groups.find((g) => keyOf(g.key) === keyOf(spot.group));
          if (group) aim(group, spot.index, spot.id);
          // Without its group, those of the tabs are still on their way, or no tab in the foreground has it.
          else if (ws.problemsUi.foreground && ready) miss([t("problems-part-tabs")]);
        } else if (spot.type === "Hidden") {
          // The groups of views in the foreground do not follow the choice of ontologies, those of texts do.
          const scoped = !ws.problemsUi.foreground || foreground.some((tab) => viewOf(tab) === null);
          const by = spot.by.filter((part) => part !== "Scope" || scoped);
          if (by.length > 0) miss(by.map((part) => t(PART[part])));
          else if (ready) miss([t("problems-part-tabs")]);
        } else if (!now.partial || now.failed) {
          drop();
          missed = worded(PROBLEM_GONE);
        }
      },
      () => {
        if (ticket.current && goal === wanted) drop();
      },
    );
  }
  const PART = { Severities: "problems-part-severities", Scope: "problems-part-ontologies", Text: "problems-part-search" } as const satisfies Record<ProblemFilterPart, string>;

  /** Brings the place of the problem `id` into sight, so that its page comes if it is not there or of an older check. */
  function aim(group: Group, index: number, id: string) {
    const key = keyOf(group.key);
    unfold(key);
    target = { id, group: key, index };
    void tick().then(() => {
      if (target?.id !== id) return;
      const row = rows.find((r) => (r.type === "problem" || r.type === "pending") && r.index === index && keyOf(r.group.key) === key);
      if (row) show(row.key);
    });
  }

  // Selected by its id once its row is there: until then another problem can stand at its place.
  $effect(() => {
    const at = target;
    if (at === null) return;
    const row = rows.find((r) => r.type === "problem" && r.d.id === at.id && keyOf(r.group.key) === at.group);
    if (!row) return;
    untrack(() => pick(row.key));
    void tick().then(() => {
      if (selected !== row.key) return;
      show(row.key);
      // The window got the focus before it had a list.
      if (document.activeElement?.matches('[data-tool="problems"]')) list?.element()?.focus({ preventScroll: true });
    });
  });

  /** The row `key` is the one chosen, by the user or for them. */
  function pick(key: string) {
    drop();
    // A menu still on its way was of the row before.
    menus.drop();
    selected = key;
  }

  /** The items in the DOM, as the list last said. */
  let sight = { start: 0, end: 30 };

  /** The state of the summary a page answers: a page of another state is asked for again. */
  function stateOf(now: Summary): string {
    return `${now.revision}|${now.stand}|${now.partial}|${now.positioned}|${JSON.stringify(now.failed)}`;
  }

  /** The pages the rows from `start` to `end` and a few around them lack, or have of an older state. */
  function missing(rows: Row[], start: number, end: number): { id: string; key: ProblemGroupKey; page: number }[] {
    const out = new Map<string, { id: string; key: ProblemGroupKey; page: number }>();
    for (let i = Math.max(0, start - 20); i < Math.min(rows.length, end + 20); i++) {
      const row = rows[i];
      if (row.type !== "pending" && !(row.type === "problem" && row.stale)) continue;
      const key = row.group.key;
      if (key.type === "Tab") continue;
      const page = Math.floor(row.index / PAGE);
      const id = `${keyOf(key)}:${page}`;
      out.set(id, { id, key, page });
    }
    return [...out.values()];
  }

  /** The ids that the rows from `start` to `end` and a few around them lack in `known`, or have of another state than
   *  `state`, each with those of its page. */
  function unknown(rows: Row[], start: number, end: number, known: Known, state: string): string[] {
    const out = new Set<string>();
    const seen = new Set<string>();
    for (const row of rows.slice(Math.max(0, start - 20), end + 20)) {
      if (row.type !== "pending" && !(row.type === "problem" && row.stale)) continue;
      const page = Math.floor(row.index / PAGE);
      const key = `${keyOf(row.group.key)}:${page}`;
      if (!row.group.ids || seen.has(key)) continue;
      seen.add(key);
      for (const id of row.group.ids.slice(page * PAGE, (page + 1) * PAGE)) if (known.get(id)?.state !== state) out.add(id);
    }
    return [...out];
  }

  /** The problems being looked up, with the state they were asked in, and those that state does not have. */
  const askedIds = new Map<string, string>();
  /** The problems of the listed groups in sight. While other groups are on their way, only what is missing: the others
   *  come with them. */
  function fillListed() {
    const state = latest;
    const wanted = unknown(rows, sight.start, sight.end, known, state).filter((id) => askedIds.get(id) !== state && (settled || !known.has(id)));
    if (wanted.length === 0) return;
    for (const id of wanted) askedIds.set(id, state);
    void withNames(call(commands.diagnosticsById(wanted)), irisInProblems).then(
      (items) => {
        const next = new Map(known);
        for (const d of items ?? []) {
          if (askedIds.get(d.id) === state) askedIds.delete(d.id);
          // An answer of an older state takes the place of nothing.
          if (state === latest || !next.has(d.id)) next.set(d.id, { state, d });
        }
        known = next;
      },
      () => {
        for (const id of wanted) if (askedIds.get(id) === state) askedIds.delete(id);
      },
    );
  }

  /** The pages of the rows in sight come from the core; what is there stays on show until the new ones arrive. */
  function fill(start: number, end: number) {
    sight = { start, end };
    if (listed) return fillListed();
    const now = summary;
    if (now === null || now.query !== query) return;
    const state = stateOf(now);
    const at = `${now.query}#${state}`;
    for (const { id, key, page } of missing(rows, start, end)) {
      if (asked.get(id) === at) continue;
      asked.set(id, at);
      void withNames(call(commands.problemPage(key, JSON.parse(now.query), page * PAGE, PAGE)), ({ items }) => irisInProblems(items))
        .then((answer) => {
          if (asked.get(id) !== at) return;
          // From other lists than the summary's (the places in the texts came meanwhile): not joined with its rows.
          // The summary is asked again; a new stand there fills the rows anew, and the check that made the other
          // lists announces them when it ends. Asking for the pages here again could go round without end.
          if (answer.stand !== now.stand) {
            asked.delete(id);
            void load();
            return;
          }
          const next = new Map(pages);
          next.set(id, { query: now.query, state, items: answer.items });
          pages = next;
        })
        .catch(() => {
          if (asked.get(id) === at) asked.delete(id);
        });
    }
  }

  /** The problem of `row` as it is now. A row of a current page is used as it is; a stale one (its page or its group
   *  is of an older check) is looked up again by its id. `null` with a message if it is gone or the lookup failed. */
  async function current(row: Extract<Row, { type: "problem" }>): Promise<Diagnostic | null> {
    if (!row.stale && settled) return row.d;
    const found = await problemsNow(ws, [row.d.id]);
    if (found?.[0]) return found[0];
    if (found) ws.notify({ kind: "info", text: PROBLEM_GONE });
    return null;
  }

  // What the user does to one group also counts for it by itself: it holds where not all are closed, too.
  function toggle(group: Group) {
    const id = keyOf(group.key);
    if (unfold(id)) return;
    const but = folding.allCollapsed[groupingOf(id)];
    setFolded([...folding.collapsed, id], groupingOf(id), but?.filter((other) => other !== id));
  }

  /** Opens the group `id`; `false` if it is open. */
  function unfold(id: string): boolean {
    if (!closed(id)) return false;
    const grouping = groupingOf(id);
    const but = folding.allCollapsed[grouping];
    const opened = but && new Set([...but, id]);
    // With the last one opened nothing is left of closing all, and one that comes later is open. It never ends by itself,
    // nor while groups are hidden or still to come: they stay closed.
    const ends = opened && complete && groups.every((group) => opened.has(keyOf(group.key)));
    setFolded(
      folding.collapsed.filter((other) => other !== id),
      grouping,
      ends ? undefined : opened && [...opened],
    );
    return true;
  }

  /** Folds to `collapsed`; `but`: all of `grouping` are closed but these. */
  function setFolded(collapsed: string[], grouping: ProblemGrouping, but: string[] | undefined) {
    const { [grouping]: _, ...others } = folding.allCollapsed;
    fold({ collapsed, allCollapsed: but ? { ...others, [grouping]: but } : others });
  }

  function expandAll(open: boolean) {
    const { collapsed, allCollapsed } = folding;
    if (!open) return fold({ collapsed, allCollapsed: { ...allCollapsed, [ws.problemGrouping]: [] } });
    const shown = new Set(narrowed === null ? collapsed : groups.map((group) => keyOf(group.key)));
    fold({ collapsed: collapsed.filter((id) => !shown.has(id)), allCollapsed: {} });
  }

  function setSeverity(severity: Severity, on: boolean) {
    const all = SEVERITIES.map((s) => s.severity);
    const current = ws.problemsUi.severities.length === 0 ? all : ws.problemsUi.severities;
    const next = on ? [...new Set([...current, severity])] : current.filter((s) => s !== severity);
    // The last one stays; no severity named means all of them.
    if (next.length > 0) ws.problemsUi.severities = next.length === all.length ? [] : next;
  }

  const shows = (severity: Severity) => pill !== null || ws.problemsUi.severities.length === 0 || ws.problemsUi.severities.includes(severity);

  const ORDERS: Record<ProblemGrouping, MessageText> = { file: msg("problems-by-file"), severity: msg("problems-by-severity"), entity: msg("problems-by-entity") };
  /** What the eye shows and hides; its menu stays open for the next one. */
  const eyeEntries = $derived<MenuEntry[]>([
    {
      kind: "submenu",
      label: t("problems-group-by"),
      items: PROBLEM_GROUPINGS.map((order): MenuEntry => ({
        kind: "item",
        label: worded(ORDERS[order]),
        checked: ws.problemGrouping === order ? "●" : "",
        run: () => { ws.problemGrouping = order; },
      })),
    },
    { kind: "separator" },
    ...SEVERITIES.map(({ severity, label }): MenuEntry => ({
      kind: "item",
      label: worded(label),
      icon: SEVERITY_ICON[severity],
      tone: severity,
      checked: shows(severity) ? "✓" : "",
      toggle: true,
      keepOpen: true,
      disabled: pill !== null,
      title: instead,
      run: () => setSeverity(severity, !shows(severity)),
    })),
    { kind: "separator" },
    {
      kind: "item",
      label: t("problems-rule-names"),
      icon: icons.tag,
      checked: ws.problemsUi.rules ? "✓" : "",
      toggle: true,
      keepOpen: true,
      run: () => (ws.problemsUi.rules = !ws.problemsUi.rules),
    },
  ]);

  /** The filters in force, a chip each: a pill alone, else the severities, the foreground tabs, the ontologies. */
  const filtered = $derived(pill ? [{ label: pill.title, title: t("problems-only-counted", { name: pill.title }), entries: [], onclear: () => (ws.pillFilter = null) }] : [
    ...(ws.problemsUi.severities.length > 0
      ? [
          {
            label: t("problems-severities"),
            title: SEVERITIES.filter(({ severity }) => shows(severity)).map(({ label }) => worded(label)).join(", "),
            entries: eyeEntries,
            onclear: () => (ws.problemsUi.severities = []),
          },
        ]
      : []),
    ...(ws.problemsUi.foreground
      ? [{ label: t("problems-foreground-tabs"), title: t("problems-foreground-tip"), entries: [], onclear: () => (ws.problemsUi.foreground = false) }]
      : []),
    ...(filters(setting)
      ? [
          {
            label: scopeLabel(setting, (doc) => ws.ontologyName(doc)),
            title: t("problems-only-files", { what: scopeLabel(setting, (doc) => ws.ontologyName(doc)) }),
            entries: scopeEntries,
            onclear: () => ws.setToolScope("problems", everything()),
          },
        ]
      : []),
  ]);

  /** Whether the check of the language targets runs, which adds problems of its own. */
  const checkingTargets = $derived(ws.tasks.some((t) => t.title.id === "task-check-targets"));
  /** Whether `groups` are all there are: those of a pill, or without a filter and a search those of finished checks that
   *  know the source texts. */
  const complete = $derived(
    settled &&
      (pill !== null ||
        (filtered.length === 0 && search === "" && answered === query && summary?.partial === false && summary.positioned && checking === null && !checkingTargets)),
  );

  /** The titles of the rules by id, as the settings show them; asked for once they are to show. */
  let ruleTitles = $state.raw<Map<string, MessageText> | null>(null);
  $effect(() => {
    if (!ws.problemsUi.rules) return;
    let current = true;
    commands.ruleCatalog().then(
      (groups) => {
        if (current) ruleTitles = new Map(groups.flatMap((group) => group.rules.map((rule) => [rule.id, rule.title] as const)));
      },
      (err) => {
        if (!current) return;
        // Their ids are left.
        ruleTitles = new Map();
        ws.report(err);
      },
    );
    return () => (current = false);
  });
  const titleOf = (group: Group) => (group.key.type === "Project" ? t("problems-of-the-project") : group.title);

  /** What shows of the problem `d` beside its words and places: the group over it, and its rule if the window shows them. */
  const shownBeside = (d: Diagnostic, group: Group) => [titleOf(group), ...(ws.problemsUi.rules && ruleTitles !== null ? [ruleName(d.rule)] : [])];

  function ruleName(id: string): string {
    const title = ruleTitles?.get(id);
    return title ? worded(title) : id;
  }

  // The rows were built anew (a group folded, new problems), or the groups they are of are known to be those of now: the
  // pages of the rows in sight come again, as the list does not tell its range when only the items changed.
  $effect(() => {
    void rows;
    void settled;
    untrack(() => queueMicrotask(() => fill(sight.start, sight.end)));
  });

  const problemRows = $derived(rows.filter((r): r is Extract<Row, { type: "problem" }> => r.type === "problem"));
  /** The rows the keys move through: groups, problems and those still loading, not the further places of a problem. */
  const keyRows = $derived(
    rows
      .filter((r): r is Exclude<Row, { type: "also" }> => r.type !== "also")
      .map((r) => ({
        row: r,
        key: r.key,
        parent: r.type === "group" ? null : rowKey.group(keyOf(r.group.key)),
        open: r.type === "group" && r.open,
        expandable: r.type === "group" && r.total > 0,
      })),
  );

  const uid = $props.id();
  const places = $derived(placesOf(keyRows));
  /** What the tree says of the row `r`. */
  const told = (r: Exclude<Row, { type: "also" }>) =>
    treeItem(uid, r.key, {
      level: r.type === "group" ? 1 : 2,
      place: places.get(r.key),
      selected: selected === r.key,
      open: r.type === "group" && r.total > 0 ? r.open : undefined,
    });

  function open(d: Diagnostic) {
    openLocation(ws, d.locations[0], d);
  }

  /** The context menus asked for: one that comes late opens only if it is still the last. */
  const menus = new Requests();

  /** The menu of the problem of `row`, at `point` (the pointer) or below `anchor` (the keys). */
  async function menuFor(row: Extract<Row, { type: "problem" }>, point: { x: number; y: number } | null, anchor: HTMLElement) {
    pick(row.key);
    await untilGoingOn(async (ticket) => {
      const d = await current(row);
      if (d && ticket.current) menu = { entries: problemMenu(ws, [d]), ...menuAt(point, rowElement(row.key) ?? anchor), label: t("problems-problem") };
    }, menus);
  }

  /** The point below `element`, for its menu. */
  function below(element: HTMLElement) {
    const { left, bottom } = element.getBoundingClientRect();
    return { x: left, y: bottom };
  }

  /** Opens the problem of `row`, as it is now. */
  async function openRow(row: Extract<Row, { type: "problem" }>) {
    ws.dropPlaces();
    const ticket = ws.session.places.next();
    const d = await current(row);
    if (d && ticket.current) open(d);
  }

  /** The element of the row `key`. */
  const rowElement = (key: string) => document.getElementById(rowId(uid, key));

  /** The row `key` comes into sight, for a menu that opens at it. By its key: an answer may come after new rows. */
  const show = (key: string) => list?.scrollToIndex(rows.findIndex((r) => r.key === key));

  /** The selected problem's row, if a problem is selected. */
  const selectedRow = () => problemRows.find((r) => r.key === selected) ?? null;

  /** Edit › Show Quick Fixes (Alt+Enter) and Apply First Quick Fix (Alt+Shift+Enter) on the selected problem, as it is
   *  now: its menu below it, or its only fix. */
  const quickFixes: NonNullable<Place["quickFixes"]> = {
    enabled: () => (selectedRow() ? true : NO_PROBLEM_SELECTED),
    show: () => {
      const row = selectedRow();
      if (row) show(row.key);
      const element = row && rowElement(row.key);
      if (row && element) void menuFor(row, null, element);
    },
    applyFirst: () => {
      const row = selectedRow();
      if (!row) return;
      void untilGoingOn(async (ticket) => {
        const d = await current(row);
        // A slow lookup does not act once the user went on (the selection moved, a menu opened, a click elsewhere).
        if (!d || !ticket.current) return;
        void applyFirstFixOf(ws, [d], () => {
          show(row.key);
          const anchor = rowElement(row.key);
          if (anchor) menu = { entries: problemMenu(ws, [d]), ...menuAt(null, anchor), label: t("problems-problem") };
        });
      }, menus);
    },
  };

  function onkeydown(event: KeyboardEvent) {
    const intent = treeKey(event, keyRows, keyRows.findIndex((r) => r.key === selected));
    if (!intent) return;
    event.preventDefault();
    drop();
    const target = keyRows[intent.index].row;
    if (intent.type === "select") {
      pick(target.key);
      list?.scrollToIndex(rows.indexOf(target));
      return;
    }
    if (intent.type === "menu") show(target.key);
    if ((intent.type === "expand" || intent.type === "collapse" || intent.type === "activate") && target.type === "group") toggle(target.group);
    else if (intent.type === "activate" && target.type === "problem") void openRow(target);
    else if (intent.type === "menu" && target.type === "problem") void menuFor(target, null, rowElement(target.key) ?? (event.currentTarget as HTMLElement));
  }

</script>

<ToolWindow
  {quickFixes}
  id="problems"
  title={t("menu-problems")}
  {layout}
  filterable
  focus={() => list?.element()}
  found={search === "" ? "" : t("found-count", { count })}
  query={typed}
  onfilter={onsearch}
  count={count > 0 ? count : null} menuTop={files} {filtered}>
  {#snippet tools()}
    <Popup entries={eyeEntries} label={t("problems-view")}>
      {#snippet button({ open, trigger })}
        <button type="button" class="ib sm" class:on={open || (ws.problemsUi.severities.length > 0 && pill === null)} aria-label={t("problems-view")} title={t("problems-view")} {...trigger}
          >{@html icons.eye}</button
        >
      {/snippet}
    </Popup>
    <button
      type="button"
      class="ib sm sevb"
      class:on={byTabs}
      aria-pressed={byTabs}
      title={t("filter-follow-tabs")}
      aria-label={t("filter-follow-tabs")}
      onclick={() => {
        const next = !byTabs;
        ws.pillFilter = null;
        ws.problemsUi.foreground = next;
      }}>{@html icons.browsers}</button
    >
    <button type="button" class="ib sm" title={t("action-expand-all")} aria-label={t("action-expand-all")} onclick={() => expandAll(true)}>{@html icons.expandAll}</button>
    <button type="button" class="ib sm" title={t("action-collapse-all")} aria-label={t("action-collapse-all")} onclick={() => expandAll(false)}>{@html icons.collapseAll}</button>
  {/snippet}
  <!-- The check runs: what is found shows, a bar beneath the head says it goes on, with the percent when the task knows it. -->
  {#if busy}
    <div class="chk"><ProgressBar value={checking?.progress ?? null} label={t("problems-check-project")} track={false} /></div>
  {/if}
  {#if missed}<ListNote text={missed} />{/if}
  {#if summary?.failed}
    <!-- The check stopped: what it says, and a way to try again. -->
    <div class="empty failed" role="alert">
      <div>{t("problems-check-stopped", { why: worded(summary.failed) })}</div>
      <button type="button" class="btn" onclick={() => void call(commands.retryCheck()).then(() => load())}>{t("button-retry")}</button>
    </div>
  {:else if summary === null}
    <div class="empty" aria-busy="true">
      {loadError ? t("problems-waiting", { task: loadError }) : t("problems-checking-dots")}<span class="bone"></span><span class="bone short"></span><span class="bone"></span>
    </div>
  {:else if pill && listed === null}
    <div class="empty" aria-busy="true"></div>
  {:else if groups.length === 0}
    <div class="empty">
      {#if pill}{t("problems-counted-gone")}{:else if ws.problemsUi.foreground && foreground.length === 0}{t("problems-no-tabs")}{:else if busy}{t("problems-check-rules")}{:else if search !== ""}{t("problems-none-found")}{:else if ws.problemsUi.foreground}{t("problems-none-foreground")}{:else}{t("problems-none")}{/if}
    </div>
  {:else}
    <div class="tree" class:noted={missed} onwheel={drop}>
      <VirtualList
        bind:this={list}
        items={rows}
        key={(r) => r.key}
        estimate={() => TREE_ROW}
        label={t("menu-problems")}
        role="tree"
        active={keyRows.some((r) => r.key === selected) ? rowId(uid, selected ?? "") : null}
        keep={selected}
        {onkeydown}
        onrange={(a, b) => fill(a, b)}
      >
        {#snippet item(r)}
          {#if r.type === "group"}
            <button
              type="button"
              tabindex="-1"
              class="grp"
              class:sel={selected === r.key}
              {...told(r)}
              onclick={() => {
                pick(r.key);
                toggle(r.group);
              }}
            >
              <span class="car" class:rot={r.open}>{@html icons.caretRight}</span>
              <span class="gt"><Hit text={titleOf(r.group)} query={search} /></span>
              <span class="cnts">
                {#each SEVERITIES as { severity } (severity)}
                  {@const count = r.group.counts[COUNT_OF[severity]]}
                  {#if count > 0}
                    {@const name = t("problems-count", { severity: oneOf(severity), count })}
                    <span class="c {severity}" role="img" aria-label={name} title={name}>{@html SEVERITY_ICON[severity]}{count}</span>
                  {/if}
                {/each}
              </span>
            </button>
          {:else if r.type === "problem"}
            <!-- svelte-ignore a11y_click_events_have_key_events, a11y_interactive_supports_focus -->
            <div
              class="pr"
              class:sel={selected === r.key}
              {...told(r)}
              onclick={() => pick(r.key)}
              ondblclick={() => void openRow(r)}
              oncontextmenu={(e) => {
                e.preventDefault();
                void menuFor(r, { x: e.clientX, y: e.clientY }, e.currentTarget);
              }}
            >
              {#if selected === r.key}
                {@const bulb = bulbOf([r.d])}
                {#if bulb}<FixBulb error={bulb.error} onopen={(element) => void menuFor(r, below(element), element)} />{/if}
              {/if}
              <span class="sev s-{r.d.severity}" role="img" aria-label={severityName(r.d.severity)}>{@html SEVERITY_ICON[r.d.severity]}</span>
              <span class="msg"
                ><Message text={r.d.message} query={search} /><FoundBy text={problemFoundBy(search, r.d, shownBeside(r.d, r.group))} query={search} /></span
              >
              <!-- Where it is in the model, as the views show it; the line only for places without one. -->
              <span class="where"
                >{#if r.d.locations[0]?.anchor}<Message text={placeOf(r.d.locations[0])} query={search} />{r.line}{:else}{r.d.locations[0]?.line ?? ""}{r.d.locations[0]?.column
                    ? `:${r.d.locations[0].column}`
                    : ""}{/if}</span
              >
              {#if ws.problemsUi.rules && ruleTitles !== null}<span class="rule"><Hit text={ruleName(r.d.rule)} query={search} /></span>{/if}
            </div>
          {:else if r.type === "also"}
            <div class="also"><Message text={alsoAt(r.at, r.d.locations[0])} query={search} /></div>
          {:else}
            <div class="pr" class:sel={selected === r.key} {...told(r)} aria-busy="true"><span class="bone"></span></div>
          {/if}
        {/snippet}
      </VirtualList>
    </div>
  {/if}
</ToolWindow>
{#if menu}<ContextMenu {menu} onclose={() => (menu = null)} />{/if}

<style>
  /* A line above the tree, which fills the rest. */
  .empty {
    padding: 16px;
    color: var(--text-faint);
    text-align: center;
  }
  .failed {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
    color: var(--text-muted);
  }
  .bone {
    display: block;
    height: 10px;
    margin: 8px 12px 0;
    border-radius: var(--radius-control);
    background: var(--border);
  }
  /* A row whose page is on its way: a visible bar, not an empty line. */
  .pr .bone {
    flex: 1;
    margin: 6px 0;
    max-width: 55%;
  }
  .bone.short {
    width: 40%;
  }
  /* The tool window's body is not a flex box: the tree fills it, so the list inside has a height and scrolls. */
  .tree {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
  }
  .tree.noted {
    top: 26px;
  }
  .tree :global(.viewport) {
    flex: 1;
    min-height: 0;
  }
  .chk {
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
    z-index: 4;
    height: 2px;
    overflow: hidden;
    background: var(--bg-hover);
  }
  /* A toggle: pressed (shown) has the field of a pressed button, off is flat; the icon keeps its color. */
  .sevb {
    border-radius: var(--radius-control);
    box-shadow: inset 0 0 0 1px transparent;
  }
  .sevb[aria-pressed="true"] {
    background: var(--bg-select);
    box-shadow: inset 0 0 0 1px var(--border-pill);
  }
  .sevb[aria-pressed="false"]:hover {
    background: var(--hover-tint);
  }
  .grp {
    display: flex;
    align-items: center;
    gap: 6px;
    width: 100%;
    height: var(--tree-row);
    /* It ends where the rows below end. */
    padding: 0 12px 0 8px;
    border: 0;
    background: none;
    color: var(--text);
    font: inherit;
    font-weight: 600;
    text-align: left;
    cursor: pointer;
  }
  .grp:hover {
    background: var(--hover-tint);
  }
  .car {
    display: inline-flex;
    transition: transform 0.12s ease;
  }
  .car.rot {
    transform: rotate(90deg);
  }
  .car :global(svg) {
    width: 11px;
    height: 11px;
  }
  .cnts {
    display: inline-flex;
    gap: 4px;
    margin-left: auto;
  }
  .c {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    padding: 0 6px 0 4px;
    border-radius: var(--radius-popup);
    background: var(--bg-hover);
    font-size: var(--size-badge);
    font-weight: 400;
  }
  .c :global(svg) {
    width: 11px;
    height: 11px;
  }
  .c.Error {
    color: var(--error);
  }
  .c.Warning {
    color: var(--squiggle-warning);
  }
  .c.WeakWarning {
    color: var(--squiggle-weak);
  }
  /* The underline of a reference under Ctrl/Cmd must not be cut off. */
  .msg {
    padding-bottom: 4px;
    margin-bottom: -4px;
  }
  .pr {
    position: relative;
    display: flex;
    align-items: baseline;
    gap: 8px;
    min-height: var(--tree-row);
    padding: 4px 12px 4px 24px;
    cursor: default;
  }
  /* In the indentation of the row. */
  .pr :global(.fix-bulb) {
    position: absolute;
    left: 5px;
    top: calc((var(--tree-row) - 16px) / 2);
  }
  .pr:hover {
    background: var(--hover-tint);
  }
  .sev {
    display: inline-flex;
    flex: none;
    align-self: center;
  }
  .sev :global(svg) {
    width: 13px;
    height: 13px;
  }
  .s-Error {
    color: var(--error);
  }
  .s-Warning {
    color: var(--squiggle-warning);
  }
  .s-WeakWarning {
    color: var(--squiggle-weak);
  }
  .s-Info {
    color: var(--text-muted);
  }
  /* It breaks between its words; a name only where it is too long for a line of its own. */
  .msg {
    min-width: 0;
    flex: 1;
    overflow: hidden;
  }
  .msg :global(:is(.ref, code)) {
    display: inline-block;
    max-width: 100%;
    vertical-align: baseline;
  }
  .where {
    flex: none;
    max-width: 30%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-muted);
    font-size: var(--size-small);
  }
  .rule {
    flex: none;
    color: var(--text-faint);
    font-size: var(--size-small);
  }
  .also {
    padding: 0 12px 2px 46px;
    color: var(--text-faint);
    font-size: var(--size-small);
  }
</style>
