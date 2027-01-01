<!--
  Constructs and profile violations for an ontology or its imports closure.
  A metrics click selects the ontology, side and tab; otherwise the active ontology tab or current ontology supplies
  the document. Background completion arrives through LanguageChanged; group items are paged near the viewport.
-->
<script lang="ts">
  import { onDestroy, onMount, untrack } from "svelte";
  import { commands, type AxiomMark, type LanguageDetails, type LanguageFilter, type LanguageGroup, type LanguageGroupKey, type LanguageItem, type TargetSide, type ViewRef, type Message as MessageText } from "../api/bindings";
  import { call, messageOf } from "../api/core";
  import { KeyedRequests, Requests } from "../async/requests";
  import { icons } from "../icons";
  import { placesOf, rowId, treeItem } from "../list/treeitem";
  import VirtualList from "../list/VirtualList.svelte";
  import type { MenuEntry } from "../shell/menu";
  import { msg, oneOf, searchOf, t, worded } from "../i18n/i18n.svelte";
  import Message from "../problems/Message.svelte";
  import { openLocation } from "../problems/navigate";
  import TagPill from "../row/TagPill.svelte";
  import TargetPopup from "../row/TargetPopup.svelte";
  import { irisInMessage, irisInTokens, shownText, withNames } from "../names.svelte";
  import Tokens from "../row/Tokens.svelte";
  import DlName from "../row/DlName.svelte";
  import { PROFILE_TITLES, targetsText, writeTargets } from "../row/targets";
  import FilterChip from "../shell/FilterChip.svelte";
  import FramedTab from "../shell/FramedTab.svelte";
  import SegmentToggle from "../shell/SegmentToggle.svelte";
  import { entityScope, filters, scopeLabel, scopeMenu, everything } from "../shell/scope";
  import type { Tab, Workspace } from "../shell/workspace.svelte";
  import { TREE_ROW } from "../view/skeleton";
  import { treeKey } from "./treekeys";
  import type { ToolLayout } from "./layout.svelte";
  import { itemFoundBy } from "./foundby";
  import FoundBy from "./FoundBy.svelte";
  import { cutTip } from "../popup/cutTip";
  import Hit from "./Hit.svelte";
  import ToolWindow from "./ToolWindow.svelte";
  import ProgressBar from "../shell/ProgressBar.svelte";

  let { ws, layout }: { ws: Workspace; layout: ToolLayout } = $props();

  const PAGE = 100;
  /** The tab of the description logic name; the others are the profiles. */
  const NAME = "name";

  type Row =
    | { type: "group"; key: string; group: LanguageGroup; open: boolean }
    | { type: "item"; key: string; group: LanguageGroup; index: number; item: LanguageItem; stale: boolean; outdated: boolean; name: string }
    | { type: "pending"; key: string; group: LanguageGroup; index: number };

  let details = $state.raw<LanguageDetails | null>(null);
  let failed = $state.raw<MessageText | null>(null);
  /** The pages loaded, by group and page number, with the question and the revision they answer, and the name of each
   *  item (`namesOf`). A page of another question is no answer to this one and does not show; one of an older revision
   *  shows until the new one comes; until then its axioms read as they do now, and `outdated` are the places of those
   *  that state something else by now or are gone. */
  interface Page {
    query: string;
    revision: number;
    items: LanguageItem[];
    names: string[];
    /** What `renamed` was when the page was asked for. */
    renamed: number;
    outdated: ReadonlySet<number>;
  }
  let pages = $state.raw(new Map<string, Page>());
  /** How often entities got other names during a search: the pages of before are asked for again, at the same revision
   *  too, and show until the new ones come. */
  let renamed = $state(0);
  /** The question the details shown answer. */
  let shownQuery = $state("");
  /** The document, side and filter of the details shown: their pages are asked with these, also while a new
   *  question is on its way. */
  let shownArgs: { doc: number; side: TargetSide; filter: LanguageFilter } | null = null;
  let opened = $state<string[]>([]);
  let selected = $state<string | null>(null);
  let list: VirtualList<Row> | undefined = $state();
  /** The document and side whose target popup is open, with the pill it hangs on; it ends when others are chosen. */
  let editing = $state.raw<{ doc: number; side: TargetSide; anchor: HTMLElement } | null>(null);
  /** What was last asked for each page (question and revision): each page is asked once per revision, and only the
   *  answer to the last question for it counts. */
  const asked = new Map<string, string>();
  const pageAsks = new KeyedRequests<string>();
  /** The same of how the axioms of a page read now. */
  const askedNow = new Map<string, string>();
  const nowAsks = new KeyedRequests<string>();
  const loads = new Requests();
  onDestroy(() => {
    loads.end();
    pageAsks.end();
    nowAsks.end();
    if (searchTimer !== null) clearTimeout(searchTimer);
    answered();
  });
  /** What the search field holds, as the core is asked with it (a moment after typing). */
  let search = $state("");
  let searchTimer: ReturnType<typeof setTimeout> | null = null;

  /** The tabs in the foreground and the views they show, for the foreground filter. */
  const foreground = $derived.by((): Tab[] => {
    if (ws.focusMode) return ws.focusTab ? [ws.focusTab] : [];
    return ws.editors.groups.flatMap((g) => {
      const tab = g.active === null ? undefined : ws.tab(g.active);
      return tab ? [tab] : [];
    });
  });
  /** The ontology shown without a choice: that of the tab in the foreground, else the current one. */
  const automatic = $derived.by((): number | null => {
    const active = ws.active === null ? undefined : ws.tab(ws.active);
    if (active?.target.type === "ontology") return active.target.doc;
    return ws.current ?? ws.infos()[0]?.id ?? null;
  });
  const doc = $derived(ws.languageUi.doc ?? automatic);
  const side = $derived(ws.languageUi.side);
  const shownTab = $derived(ws.languageUi.tab);
  const setting = $derived(ws.treeScope("language"));
  const name = $derived(doc === null ? "" : ws.ontologyName(doc));

  function viewOf(tab: Tab): ViewRef | null {
    if (tab.target.type === "entity") return { type: "Entity", iri: tab.target.iri };
    if (tab.target.type === "ontology") return { type: "Ontology", doc: tab.target.doc };
    return null;
  }
  const filter = $derived<LanguageFilter>({
    views: ws.languageUi.foreground ? foreground.map(viewOf).filter((v): v is ViewRef => v !== null) : null,
    scope: entityScope(setting, ws.current),
    ...searchOf(search),
  });

  /** What the window is asked now. While the details answer another question, the rows stay but lead nowhere. */
  const question = $derived(JSON.stringify([doc, side, filter]));
  const canEdit = $derived(doc !== null && details?.doc === doc && details.side === side && details.target_unavailable === null);
  const edited = $derived(canEdit && editing !== null && editing.doc === doc && editing.side === side ? editing : null);

  /** Who waits for the next answer of the core. */
  let waiting: (() => void)[] = [];
  function answered() {
    const all = waiting;
    waiting = [];
    for (const next of all) next();
  }
  /** Waits until the details answer `asked` and are computed; false if the question changed or they failed. */
  async function settled(asked: string): Promise<boolean> {
    while (loads.alive && question === asked && failed === null) {
      if (details !== null && !details.pending && shownQuery === asked) return true;
      await new Promise<void>((next) => waiting.push(next));
    }
    return false;
  }

  const keyOf = (key: LanguageGroupKey): string => (key.type === "Construct" ? key.letter : key.profile);
  const tabOf = (key: LanguageGroupKey): string => (key.type === "Construct" ? NAME : key.profile);

  async function load() {
    if (doc === null) {
      details = null;
      answered();
      return;
    }
    const ticket = loads.next();
    const asks = untrack(() => question);
    try {
      const answer = await call(commands.languageDetails(doc, side, filter));
      if (!ticket.current) return;
      failed = null;
      // Another question: what showed answers another one, placeholders until its pages come. A new revision of the
      // same question keeps the pages on show; they are asked for again.
      if (asks !== shownQuery) {
        pages = new Map();
        asked.clear();
        pageAsks.clear();
        askedNow.clear();
        nowAsks.clear();
      }
      shownQuery = asks;
      shownArgs = { doc: answer.doc, side, filter };
      details = answer;
      const focus = ws.languageUi.focus;
      const group = focus === null ? undefined : answer.groups.find((g) => keyOf(g.key) === focus && g.key.type === "Construct");
      if (group) {
        if (!opened.includes(focus!)) opened = [...opened, focus!];
        selected = `g:${focus}`;
        ws.languageUi = { ...ws.languageUi, focus: null };
        queueMicrotask(() => list?.scrollToIndex(rows.findIndex((r) => r.key === selected)));
      }
    } catch (err) {
      if (ticket.current) failed = messageOf(err);
    } finally {
      answered();
    }
  }

  $effect(() => {
    void question;
    void ws.revision;
    void load();
  });

  onMount(() => {
    // The search finds entities by their names: other names can find other items.
    const otherNames = () => {
      if (filter.text === null) return;
      renamed++;
      void load();
    };
    const stops = [
      ws.onLanguage((changed) => {
        if (changed === doc) void load();
      }),
      ws.onNames(otherNames),
      ws.onIndexReady(otherNames),
    ];
    return () => {
      for (const stop of stops) stop();
    };
  });

  /** The tabs: the name, then each profile with whether it is met and how many violations it has. */
  const tabs = $derived.by(() => {
    const groups = details?.groups ?? [];
    return [
      { id: NAME, group: null as LanguageGroup | null },
      ...groups.filter((g) => g.key.type === "Profile").map((g) => ({ id: keyOf(g.key), group: g as LanguageGroup | null })),
    ];
  });
  const profileGroup = $derived(shownTab === NAME ? null : (details?.groups.find((g) => tabOf(g.key) === shownTab) ?? null));

  const pendingKey = (group: string, index: number) => `p:${group}:${index}`;
  /** The page whose entry goes by a name alone, where several pages have the name: the one that had it first, until it
   *  has it no more. Pages come in any order, and the entry selected keeps its key as another page comes. */
  const holders = new Map<string, number>();
  const rows = $derived.by((): Row[] => {
    const out: Row[] = [];
    const items = (group: LanguageGroup, id: string) => {
      const named = new Map<string, number[]>();
      for (let page = 0; page * PAGE < group.count; page++) {
        const loaded = pages.get(`${id}:${page}`);
        if (loaded?.query !== shownQuery) continue;
        for (const name of loaded.names) named.set(name, [...(named.get(name) ?? []), page]);
      }
      for (const [name, there] of named) {
        const own = `i:${id}:${name}`;
        if (!there.includes(holders.get(own) ?? -1)) holders.set(own, there[0]);
      }
      for (let index = 0; index < group.count; index++) {
        const page = Math.floor(index / PAGE);
        const loaded = pages.get(`${id}:${page}`);
        const answers = loaded?.query === shownQuery ? loaded : undefined;
        const item = answers?.items[index % PAGE];
        const name = answers?.names[index % PAGE] ?? "";
        const stale = answers !== undefined && details !== null && (answers.revision < details.revision || answers.renamed !== renamed);
        if (!item) {
          out.push({ type: "pending", key: pendingKey(id, index), group, index });
          continue;
        }
        // Named after the entry, not its place: the selection stays on it as others come and go. The same name can be
        // in two pages, as each names its own.
        const own = `i:${id}:${name}`;
        const key = holders.get(own) === page ? own : `${own}@${page}`;
        out.push({ type: "item", key, group, index, item, stale, outdated: stale && (answers.outdated.has(index % PAGE) || (details?.pending === true && item.row === null)), name });
      }
    };
    if (profileGroup) {
      items(profileGroup, keyOf(profileGroup.key));
      return out;
    }
    for (const group of details?.groups ?? []) {
      if (group.key.type !== "Construct") continue;
      const id = keyOf(group.key);
      const open = opened.includes(id) && group.count > 0;
      out.push({ type: "group", key: `g:${id}`, group, open });
      if (open) items(group, id);
    }
    return out;
  });

  // A row selected while it was loading: once its entry is there, that is the selected row.
  $effect(() => {
    const at = selected;
    if (at === null || !at.startsWith("p:")) return;
    const row = rows.find((r) => r.type === "item" && pendingKey(keyOf(r.group.key), r.index) === at);
    if (row) selected = row.key;
  });

  let sight = { start: 0, end: 30 };
  // The rows were built anew (a group opened, new counts, another tab): the pages in sight come, as the list does not
  // tell its range when only the items changed.
  $effect(() => {
    void rows;
    untrack(() => queueMicrotask(() => fill(sight.start, sight.end)));
  });

  /** The pages of the rows in sight come from the core: those not there and those of an older revision. While the
   *  details are computed, the core has none, only how the axioms shown read now. */
  function fill(start: number, end: number) {
    sight = { start, end };
    if (doc === null || details === null) return;
    for (let i = Math.max(0, start - 20); i < Math.min(rows.length, end + 20); i++) {
      const row = rows[i];
      if (row.type !== "pending" && !(row.type === "item" && row.stale)) continue;
      const page = Math.floor(row.index / PAGE);
      const loading = !details.pending ? loadPage(row.group, page) : row.type === "item" ? readNow(row.group, page) : Promise.resolve(null);
      loading.catch((err: unknown) => console.debug("language page", err));
    }
  }

  /** Asks how the axioms of page `page` of `group` read now, once per revision: the items keep what they say, counts and
   *  places of the older revision, and take the names of now. */
  async function readNow(group: LanguageGroup, page: number): Promise<void> {
    const pageId = `${keyOf(group.key)}:${page}`;
    const from = pages.get(pageId);
    if (from === undefined || details === null) return;
    const at = `${from.query}#${from.revision}#${details.revision}`;
    if (askedNow.get(pageId) === at) return;
    const marks: AxiomMark[] = [];
    const places: number[] = [];
    from.items.forEach((item, place) => {
      if (item.row === null || item.mark === null) return;
      marks.push({ id: item.row.id, mark: item.mark });
      places.push(place);
    });
    if (marks.length === 0) return;
    const ticket = nowAsks.next(pageId);
    askedNow.set(pageId, at);
    try {
      const answer = await call(commands.languageAxiomsNow(marks));
      // A page that came meanwhile is newer than what this one says.
      if (!ticket.current || pages.get(pageId) !== from) return;
      const items = [...from.items];
      const outdated = new Set<number>();
      answer.axioms.forEach((now, i) => {
        if (now === null) outdated.add(places[i]);
        else items[places[i]] = { ...items[places[i]], ...now };
      });
      pages = new Map(pages).set(pageId, { ...from, items, outdated });
    } catch (err) {
      if (ticket.current) askedNow.delete(pageId);
      throw err;
    }
  }

  /** The entities the items of a page name. */
  function* irisInItems({ items }: { items: LanguageItem[] }): Generator<string> {
    for (const { message, row } of items) {
      if (message) yield* irisInMessage(message);
      if (row) yield* irisInTokens(row.tokens);
    }
  }

  /** Asks for page `page` of `group`, once per question and revision; with `again` also when it was asked. Resolves
   *  the items, or `null` when a newer question for the page came meanwhile or the core computes them again. */
  async function loadPage(group: LanguageGroup, page: number, again = false): Promise<LanguageItem[] | null> {
    const args = shownArgs;
    if (args === null || details === null) return null;
    const pageId = `${keyOf(group.key)}:${page}`;
    const query = shownQuery;
    const names = renamed;
    const at = `${query}#${details.revision}#${names}`;
    if (asked.get(pageId) === at && !again) return null;
    // Each ask is its own: a second one for the same page and revision makes the first one stale too.
    const ticket = pageAsks.next(pageId);
    asked.set(pageId, at);
    try {
      const answer = await withNames(call(commands.languagePage(args.doc, args.side, group.key, args.filter, page * PAGE, PAGE)), irisInItems);
      if (!ticket.current) return null;
      if (answer.pending) {
        // The model changed since the details came: they come again, and the page with them.
        asked.delete(pageId);
        await load();
        return null;
      }
      const next = new Map(pages);
      next.set(pageId, { query, revision: answer.revision, items: answer.items, names: namesOf(answer.items), renamed: names, outdated: new Set() });
      pages = next;
      return answer.items;
    } catch (err) {
      if (ticket.current) asked.delete(pageId);
      throw err;
    }
  }

  /** What each of `items` is named by in every revision: its axiom (its place without one, as a line moves with every
   *  change above it) and its kind, with how many before it in its page have the same. */
  function namesOf(items: LanguageItem[]): string[] {
    const seen = new Map<string, number>();
    return items.map((item) => {
      const name = JSON.stringify([item.location?.axiom ?? item.row?.id ?? item.location, item.category]);
      const n = seen.get(name) ?? 0;
      seen.set(name, n + 1);
      return `${name}#${n}`;
    });
  }

  /** The item of `row` as it is now: the row's own if its page is current, else the one of the same name in its page
   *  asked anew once it is computed, or `null` with a message if it is gone from there. Nothing for a row of another question
   *  than the one asked now. */
  async function current(row: Extract<Row, { type: "item" }>): Promise<LanguageItem | null> {
    const asked = shownQuery;
    if (question !== asked) return null;
    if (!row.stale) return row.item;
    const page = Math.floor(row.index / PAGE);
    try {
      // A newer ask for the page (another key press) or a change of the model replaced this one: asked once more.
      let items: LanguageItem[] | null = null;
      for (let tries = 0; items === null && tries < 3; tries++) {
        if (!(await settled(asked))) return null;
        items = await loadPage(row.group, page, true);
      }
      if (items === null || question !== asked) return null;
      const at = namesOf(items).indexOf(row.name);
      if (at >= 0) return items[at];
      ws.notify({ kind: "info", text: msg("language-item-gone") });
    } catch (err) {
      ws.report(err);
    }
    return null;
  }

  /** Opens the item of `row`, as it is now. */
  async function openRow(row: Extract<Row, { type: "item" }>) {
    if (!row.stale && shownQuery === question) {
      open(row.item);
      return;
    }
    const item = await current(row);
    if (item) open(item);
  }

  function toggle(group: LanguageGroup) {
    const id = keyOf(group.key);
    opened = opened.includes(id) ? opened.filter((o) => o !== id) : [...opened, id];
  }

  function open(item: LanguageItem) {
    if (item.location) openLocation(ws, item.location, null);
  }

  function choose(tab: string) {
    ws.languageUi = { ...ws.languageUi, tab };
    selected = null;
  }

  /** The rows as the keys see them: an entry hangs under its group (none in the flat list of a profile). */
  const keyRows = $derived(
    rows.map((r) => ({
      key: r.key,
      parent: r.type === "group" || profileGroup !== null ? null : `g:${keyOf(r.group.key)}`,
      open: r.type === "group" && r.open,
      expandable: r.type === "group" && r.group.count > 0,
    })),
  );

  const uid = $props.id();
  const places = $derived(placesOf(keyRows));
  /** What the tree says of the row `r`; the entries of a profile stand at the top. */
  const told = (r: Row) =>
    treeItem(uid, r.key, {
      level: r.type === "group" || profileGroup !== null ? 1 : 2,
      place: places.get(r.key),
      selected: selected === r.key,
      open: r.type === "group" && r.group.count > 0 ? r.open : undefined,
    });

  function onkeydown(event: KeyboardEvent) {
    const intent = treeKey(event, keyRows, rows.findIndex((r) => r.key === selected));
    if (!intent) return;
    event.preventDefault();
    const row = rows[intent.index];
    if (intent.type === "select") {
      selected = row.key;
      list?.scrollToIndex(intent.index);
    } else if ((intent.type === "expand" || intent.type === "collapse" || intent.type === "activate") && row.type === "group") toggle(row.group);
    else if (intent.type === "activate" && row.type === "item") void openRow(row);
  }

  function tabKey(event: KeyboardEvent) {
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
    const at = tabs.findIndex((t) => t.id === shownTab);
    const next = tabs[(at + (event.key === "ArrowRight" ? 1 : -1) + tabs.length) % tabs.length];
    choose(next.id);
    (event.currentTarget as HTMLElement).querySelector<HTMLElement>(`[data-tab="${next.id}"]`)?.focus();
    event.preventDefault();
  }

  async function setTargets(of: number, on: TargetSide, targets: string[], expected: string[]): Promise<string[] | null> {
    try {
      const found = await writeTargets(of, on, targets, expected);
      void load();
      return found;
    } catch (err) {
      failed = messageOf(err);
      return null;
    }
  }

  const scopeEntries = $derived(
    scopeMenu(
      t("language-count-of"),
      setting,
      (next) => ws.setToolScope("language", next),
      () => ws.chooseOntologies(t("language-count-of"), () => ws.treeScope("language"), (next) => ws.setToolScope("language", next)),
      ws.infos().length === 0,
    ),
  );
  /** The ontologies to show, and following the foreground tab. */
  const ontologyEntries = $derived<MenuEntry[]>([
    { kind: "heading", label: t("language-show-of") },
    {
      kind: "item",
      label: t("language-foreground"),
      title: t("language-foreground-choice-tip"),
      checked: ws.languageUi.doc === null ? "●" : "",
      run: () => (ws.languageUi = { ...ws.languageUi, doc: null }),
    },
    { kind: "separator" },
    ...ws.infos().map(
      (info): MenuEntry => ({
        kind: "item",
        label: ws.ontologyName(info.id),
        title: info.path.path,
        checked: ws.languageUi.doc === info.id ? "●" : "",
        run: () => (ws.languageUi = { ...ws.languageUi, doc: info.id }),
      }),
    ),
  ]);
  const counted = $derived((profileGroup ? [profileGroup] : (details?.groups ?? []).filter((g) => g.key.type === "Construct")).reduce((n, g) => n + g.count, 0));
  const all = $derived((profileGroup ? [profileGroup] : (details?.groups ?? []).filter((g) => g.key.type === "Construct")).reduce((n, g) => n + g.total, 0));
  const narrowed = $derived(details?.filtered === true);
  const targetText = $derived(targetsText(details?.targets ?? []));

  let strip: HTMLElement | undefined = $state();
</script>

<ToolWindow
  id="language"
  title={t("language-window")}
  {layout}
  menuTop={scopeEntries}
  filterable
  focus={() => list?.element() ?? strip?.querySelector<HTMLElement>('[aria-selected="true"]')}
  found={search === "" || !details ? "" : t("language-found", { count: counted })}
  onfilter={(text) => {
    if (searchTimer !== null) clearTimeout(searchTimer);
    searchTimer = setTimeout(() => (search = text.trim()), text === "" ? 0 : 150);
  }}
>
  {#snippet bar()}
    {#if doc !== null}
      <!-- svelte-ignore a11y_interactive_supports_focus -->
      <div bind:this={strip} class="strip" role="tablist" aria-label={t("language-of", { name })} onkeydown={tabKey}>
        {#each tabs as entry (entry.id)}
          {@const on = entry.id === shownTab}
          <!-- Never „first“: the title stands left of the tabs, the first one curves into the line as the others. -->
          <FramedTab active={on} extra={entry.group?.met === false ? "unmet" : ""}>
            <button
              type="button"
              role="tab"
              class="ltab"
              data-tab={entry.id}
              aria-selected={on}
              tabindex={on ? 0 : -1}
              title={entry.group === null ? t("language-dl-named", { name: details?.expressivity ?? "…" }) : `${PROFILE_TITLES[entry.id]}: ${entry.group.met ? t("language-met") : t("language-not-met", { count: entry.group.total })}`}
              onclick={() => choose(entry.id)}
            >
              {#if entry.group === null}
                {#if details?.expressivity}
                  <span class="dl"><DlName name={details.expressivity} /></span>
                {:else}
                  <span class="bone" aria-busy="true" role="img" aria-label={t("computing")}></span>
                {/if}
              {:else}
                <span class="pn">{entry.id}</span>
                {#if entry.group.met}<span class="met" role="img" aria-label={t("language-met")}>{@html icons.check}</span>{:else}<span class="vc">{entry.group.count}</span>{/if}
              {/if}
            </button>
          </FramedTab>
        {/each}
      </div>
      <span class="targets">
        <span class="tl">{t("language-targets")}</span>
        <TagPill
          text={targetText ?? t("language-targets-none")}
          none={targetText === null}
          open={edited !== null}
          disabled={!canEdit}
          title={details?.doc === doc && details?.target_unavailable ? worded(details.target_unavailable) : t("language-targets-tip", { side: oneOf(side) })}
          label={t("language-targets-are", { side: oneOf(side), targets: targetText ?? msg("none") })}
          onclick={(e) => {
            if (doc !== null && canEdit) editing = { doc, side, anchor: e.currentTarget as HTMLElement };
          }}
        />
      </span>
    {/if}
  {/snippet}
  {#snippet filterBar()}
    {#if doc !== null}
      <FilterChip
        label={name}
        title={ws.languageUi.doc === null ? t("language-filter-tip-foreground", { name }) : t("language-filter-tip", { name })}
        entries={ontologyEntries}
        onclear={ws.languageUi.doc === null ? null : () => (ws.languageUi = { ...ws.languageUi, doc: null })}
      />
    {/if}
    <SegmentToggle
      label={t("language-choose-scope")}
      value={side}
      options={[
        { value: "Ontology", icon: icons.cube, label: t("kind-ontology"), title: t("language-ontology-tip") },
        { value: "Closure", icon: icons.stack, label: t("language-closure"), title: t("language-closure-tip") },
      ]}
      onchange={(next) => (ws.languageUi = { ...ws.languageUi, side: next })}
    />
    {#if ws.languageUi.foreground}
      <FilterChip
        label={t("problems-foreground-tabs")}
        detail={narrowed ? t("language-of-count", { count: counted, all }) : ""}
        title={t("language-foreground-tip")}
        entries={[]}
        onclear={() => (ws.languageUi = { ...ws.languageUi, foreground: false })}
      />
    {/if}
    {#if filters(setting)}
      <FilterChip
        label={scopeLabel(setting, (d) => ws.ontologyName(d))}
        title={t("language-only-tip", { name: scopeLabel(setting, (d) => ws.ontologyName(d)) })}
        entries={scopeEntries}
        onclear={() => ws.setToolScope("language", everything())}
      />
    {/if}
  {/snippet}
  {#snippet tools()}
    <button
      type="button"
      class="ib sm"
      class:on={ws.languageUi.foreground}
      aria-pressed={ws.languageUi.foreground}
      title={t("filter-follow-tabs")}
      aria-label={t("filter-follow-tabs")}
      onclick={() => (ws.languageUi = { ...ws.languageUi, foreground: !ws.languageUi.foreground })}>{@html icons.browsers}</button
    >
  {/snippet}
  <div class="body">
    <!-- What was computed before shows on; a bar beneath the head says that it is computed again. -->
    {#if doc !== null && !failed && details?.pending}
      <div class="chk"><ProgressBar value={null} label={t("computing")} track={false} /></div>
    {/if}
    {#if doc === null}
      <div class="empty">{t("language-no-ontology")}</div>
    {:else}
      {#if failed}
        <div class="empty failed" role="alert">{worded(failed)}</div>
      {:else if details === null}
        <div class="empty" aria-busy="true">{t("language-explaining")}</div>
      {:else if profileGroup?.met === true}
        <div class="empty ok" role="status"><span class="met">{@html icons.check}</span>{t("language-met-none")}</div>
      {:else if rows.length === 0}
        <div class="empty">{search !== "" ? t("language-nothing") : narrowed ? t("language-nothing-filtered") : t("language-no-axioms")}</div>
      {:else}
        <div class="tree" class:pending={details.pending || shownQuery !== question}>
          <VirtualList
            bind:this={list}
            items={rows}
            key={(r) => r.key}
            estimate={() => TREE_ROW}
            label={t("language-window")}
            role="tree"
            active={rows.some((r) => r.key === selected) ? rowId(uid, selected ?? "") : null}
            keep={selected}
            {onkeydown}
            onrange={(a, b) => fill(a, b)}
          >
            {#snippet item(r)}
              {#if r.type === "group"}
                {@const letter = r.group.key.type === "Construct" ? r.group.key.letter : ""}
                <button
                  type="button"
                  tabindex="-1"
                  class="grp"
                  class:sel={selected === r.key}
                  {...told(r)}
                  disabled={r.group.count === 0}
                  onclick={() => {
                    selected = r.key;
                    toggle(r.group);
                  }}
                >
                  <span class="car" class:rot={r.open} class:hide={r.group.count === 0}>{@html icons.caretRight}</span>
                  <span class="gl"><DlName name={letter} /></span>
                  <span class="gt">{worded(r.group.title)}</span>
                  {#if r.group.detail}<span class="gd">{worded(r.group.detail)}</span>{/if}
                  <span class="cnt">{r.group.count === r.group.total ? r.group.count : `${r.group.count} / ${r.group.total}`}</span>
                </button>
              {:else if r.type === "item"}
                <!-- svelte-ignore a11y_click_events_have_key_events, a11y_interactive_supports_focus -->
                <div
                  class="it"
                  class:flat={profileGroup !== null}
                  class:sel={selected === r.key}
                  {...told(r)}
                  onclick={() => (selected = r.key)}
                  ondblclick={() => void openRow(r)}
                >
                  <!-- As in the Problems window: what it is, where, and its kind small and grey at the end. -->
                  {#if r.item.message}
                    <span class="msg"><Message text={r.item.message} query={search} /><FoundBy text={itemFoundBy(search, r.item)} query={search} /></span>
                    {#if r.item.row}<span class="where ax" use:cutTip={shownText(r.item.row.tokens)}><Tokens tokens={r.item.row.tokens} query={search} /></span>{/if}
                  {:else if r.item.row}
                    <span class="found"
                      ><span class="msg ax" use:cutTip={shownText(r.item.row.tokens)}><Tokens tokens={r.item.row.tokens} query={search} /></span><FoundBy text={itemFoundBy(search, r.item)} query={search} /></span
                    >
                  {/if}
                  {#if r.outdated}<span class="rule" title={t("language-item-outdated-tip")}>{t("language-item-outdated")}</span>{/if}
                  {#if r.item.category}<span class="rule"><Hit text={worded(r.item.category)} query={search} /></span>{/if}
                </div>
              {:else}
                <div class="it" class:flat={profileGroup !== null} class:sel={selected === r.key} {...told(r)} aria-busy="true"><span class="bone"></span></div>
              {/if}
            {/snippet}
          </VirtualList>
        </div>
      {/if}
    {/if}
  </div>
</ToolWindow>
{#if edited}
  {@const of = edited}
  <TargetPopup
    heading={t("language-targets-of-named", { side: oneOf(side), name })}
    current={(details?.targets ?? []).map((t) => t.text)}
    anchor={of.anchor}
    onapply={(targets, expected) => setTargets(of.doc, of.side, targets, expected)}
    onclose={() => (editing = null)}
  />
{/if}

<style>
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
  /* Keep the controls above the scrolling tree. */
  .body {
    position: relative;
    height: 100%;
    display: flex;
    flex-direction: column;
    min-height: 0;
    overflow: hidden;
  }
  .empty {
    padding: 16px 12px;
    color: var(--text-faint);
    font-size: var(--size-small);
    text-align: center;
  }
  .empty.ok {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    color: var(--text-muted);
  }
  .failed {
    color: var(--error-text);
  }
  /* The tabs as the editor's (FramedTab), in the head or on a line of their own. */
  .strip {
    display: flex;
    align-items: stretch;
    min-width: 0;
    overflow: hidden;
    flex: 1;
    /* Room for the curves at the feet of the first and the last tab when they are active. */
    padding: 0 6px;
  }
  .strip :global(.tab) {
    padding: 0 8px;
    font-size: var(--size-list);
  }
  .strip :global(.tab.unmet:not(.on)) {
    color: var(--text-faint);
  }
  .ltab {
    display: flex;
    align-items: center;
    gap: 5px;
    height: 100%;
    padding: 0;
    border: 0;
    background: none;
    color: inherit;
    font: inherit;
    cursor: pointer;
  }
  .ltab:focus-visible {
    outline: 1px solid var(--focus);
    outline-offset: -1px;
    border-radius: var(--radius-small);
  }
  .targets {
    flex: none;
    display: flex;
    align-items: center;
    gap: 6px;
    padding-left: 8px;
  }
  .pn {
    font-family: var(--font-mono);
    font-size: var(--size-small);
  }
  .vc {
    color: var(--warning-text);
    font-size: var(--size-badge);
  }
  .tl {
    color: var(--text-faint);
    font-size: var(--size-small);
    flex: none;
  }
  .gl {
    min-width: 16px;
    text-align: center;
  }
  .tree {
    flex: 1;
    min-height: 0;
  }
  .tree.pending {
    cursor: progress;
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
    font-size: var(--size-mono);
    text-align: left;
    cursor: pointer;
  }
  .grp:disabled {
    cursor: default;
    color: var(--text-muted);
  }
  /* `:where`: no stronger than the ground of a selected row (`.rows`). */
  .grp:hover:where(:not(:disabled)),
  .it:hover {
    background: var(--hover-tint);
  }
  .car {
    display: inline-flex;
    width: 12px;
    height: 12px;
    transition: transform 0.12s;
  }
  .car.rot {
    transform: rotate(90deg);
  }
  .car.hide {
    visibility: hidden;
  }
  .met {
    display: inline-flex;
    width: 12px;
    height: 12px;
    color: var(--success);
  }
  .gt {
    white-space: nowrap;
  }
  .gd {
    color: var(--text-faint);
    font-size: var(--size-small);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .cnt {
    margin-left: auto;
    color: var(--text-faint);
    font-size: var(--size-small);
  }
  .it {
    display: flex;
    align-items: baseline;
    gap: 8px;
    padding: 4px 12px 4px 34px;
    font-size: var(--size-mono);
    min-height: var(--tree-row);
    cursor: pointer;
  }
  .it.flat {
    padding-left: 12px;
  }
  /* As in the Problems window: it breaks between its words, an axiom stays on one line. */
  .msg {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    color: var(--text);
    /* The underline of a reference under Ctrl/Cmd must not be cut off. */
    padding-bottom: 4px;
    margin-bottom: -4px;
  }
  .msg.ax {
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  /* The axiom gives way to what the search found it by, which takes at most 60 % of the width, also beside a short axiom,
     and breaks there. */
  .found {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: baseline;
    gap: 6px;
  }
  .found .msg {
    flex: 0 1 auto;
  }
  .found > :global(.by) {
    flex: none;
    max-width: 60%;
  }
  .msg:not(.ax) :global(:is(.ref, code)) {
    display: inline-block;
    max-width: 100%;
    vertical-align: baseline;
  }
  .where {
    flex: 0 1 auto;
    max-width: 40%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .ax {
    font-family: var(--font-mono);
    font-size: var(--size-small);
  }
  .where.ax {
    color: var(--text-muted);
  }
  /* One line: the tokens (and the references in them, which keep their spaces) do not wrap. */
  .ax :global(*) {
    white-space: nowrap;
  }
  .rule {
    flex: none;
    color: var(--text-faint);
    font-size: var(--size-small);
  }
  .bone {
    width: 70px;
    height: 12px;
  }
</style>
