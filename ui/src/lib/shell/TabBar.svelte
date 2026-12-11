<!--
  One group's tab strip, overflow list and actions. Geometry/scroll/listener state lives here; tabbar.ts supplies
  pure policies. Context actions use the clicked tab, the ⋮ menu the active tab. Arrow/Home/End move keyboard focus
  independently of activation. Drag targets arrive from EditorArea as a gap indexed without the dragged tab.
-->
<script lang="ts">
  import { tick, untrack } from "svelte";
  import { commands } from "../api/bindings";
  import { call } from "../api/core";
  import { icons } from "../icons";
  import { changeUiSetting } from "../settings.svelte";
  import { overlayScroll } from "../scroll/overlay";
  import { wheelPixels } from "../scroll/wheel";
  import type { Group } from "./groups.svelte";
  import ContextMenu from "./ContextMenu.svelte";
  import Popup from "./Popup.svelte";
  import {
    ANIMATION_MS,
    focusStep,
    glide,
    grow,
    hiddenTabs,
    motion,
    overflowMenu,
    revealScroll,
    SHADE,
    TAB_GAP,
    tabMenu,
    type BarTab,
  } from "./tabbar";
  import type { MenuEntry } from "./menu";
  import TabButton from "./TabButton.svelte";
  import ViewToggle from "./ViewToggle.svelte";
  import type { Tab, Workspace } from "./workspace.svelte";

  let {
    ws,
    group,
    gap = null,
    dragged = null,
    quiet = false,
    ondragtab,
  }: {
    ws: Workspace;
    group: Group;
    /** Where a dragged tab would go: before `index` of the tabs without `dragged`, `width` wide; the gap shows a
     *  picture of it (`title`, kind badge). */
    gap?: { index: number; width: number; title: string; letter: string; badge?: string } | null;
    /** The tab being dragged in this window, collapsed at its place. */
    dragged?: string | null;
    /** A drop just placed the tabs: nothing animates. */
    quiet?: boolean;
    /** A press on a tab, which may become a drag. */
    ondragtab?: (event: PointerEvent, tab: string) => void;
  } = $props();

  const tabs = $derived(group.tabs.map((id) => ws.tab(id)).filter((t): t is Tab => t !== undefined));
  const active = $derived(ws.tab(group.active));
  /** For each tab, its index among the tabs that are not dragged. */
  const rest = $derived.by(() => {
    let n = 0;
    return tabs.map((t) => (t.id === dragged ? -1 : n++));
  });
  const restCount = $derived(rest.filter((i) => i >= 0).length);

  let strip: HTMLDivElement | undefined = $state();
  /** The tabs not wholly shown, left and right. */
  let hidden: { left: string[]; right: string[] } = $state({ left: [], right: [] });
  /** The context menu: for which tab, where. */
  let context: { tab: string; left: number; top: number } | null = $state(null);
  /** Where the wheel scrolls the strip to, and the frame that glides there. */
  let wheelTarget: number | null = null;
  let gliding = 0;
  /** Where the glide is, unrounded. */
  let glidePos = 0;
  /** Where the gap starts in the strip, for the picture of the dragged tab in it. */
  let gapLeft = $state(0);

  function cells(): HTMLElement[] {
    return [...(strip?.querySelectorAll<HTMLElement>(":scope > .etab") ?? [])].filter((c) => group.tabs.includes(c.dataset.tab ?? ""));
  }

  function cell(id: string): HTMLElement | undefined {
    return cells().find((c) => c.dataset.tab === id);
  }

  function measure() {
    if (!strip) return;
    const list = cells();
    const found = hiddenTabs(
      list.map((c) => ({ x: c.offsetLeft, w: c.offsetWidth })),
      { x: strip.scrollLeft, w: strip.clientWidth },
    );
    const ids = (indices: number[]) => indices.map((i) => list[i].dataset.tab ?? "");
    const next = { left: ids(found.left), right: ids(found.right) };
    if (next.left.join("\n") !== hidden.left.join("\n") || next.right.join("\n") !== hidden.right.join("\n")) hidden = next;
    // The view shows the tab's badge and title above its content while the tab is out of sight.
    for (const id of group.tabs) {
      const off = next.left.includes(id) || next.right.includes(id);
      if (off !== ws.offBar.has(id)) {
        if (off) ws.offBar.add(id);
        else ws.offBar.delete(id);
      }
    }
    shade();
    // Kept with the UI state.
    ws.tabScroll[group.id] = strip.scrollLeft;
  }

  /** Whether tabs are cut off at either end, for the shades. */
  let cut = $state({ left: false, right: false });
  function shade() {
    if (!strip) return;
    const next = { left: strip.scrollLeft > 0.5, right: strip.scrollLeft + strip.clientWidth < strip.scrollWidth - 0.5 };
    if (next.left !== cut.left || next.right !== cut.right) cut = next;
  }

  /** Glides the strip to `target`: a quarter of the way each frame, so the wheel moves it at once and evenly (the
   *  WebView's smooth scrolling starts slowly and then jumps when the wheel turns on). */
  function glideTo(target: number) {
    if (!strip) return;
    wheelTarget = target;
    if (motion() === 0) {
      strip.scrollLeft = target;
      wheelTarget = null;
      return;
    }
    if (gliding !== 0) return;
    glidePos = strip.scrollLeft;
    const step = () => {
      if (!strip || wheelTarget === null) {
        gliding = 0;
        return;
      }
      const rest = wheelTarget - glidePos;
      if (Math.abs(rest) < 0.5) {
        strip.scrollLeft = wheelTarget;
        wheelTarget = null;
        gliding = 0;
        return;
      }
      glidePos += rest / 4;
      strip.scrollLeft = glidePos;
      gliding = requestAnimationFrame(step);
    };
    gliding = requestAnimationFrame(step);
  }

  function scrollTo(left: number) {
    if (!strip) return;
    if (gliding !== 0) cancelAnimationFrame(gliding);
    gliding = 0;
    wheelTarget = null;
    if (typeof strip.scrollTo === "function") strip.scrollTo({ left, behavior: motion() > 0 ? "smooth" : "auto" });
    else strip.scrollLeft = left;
  }

  /** Scrolls the strip so that tab `id` shows wholly. */
  function reveal(id: string | null) {
    const c = id === null ? undefined : cell(id);
    if (!strip || !c) return;
    // With the curves at its foot, clear of the shades at the ends.
    const pad = Math.max(SHADE, Number.parseFloat(getComputedStyle(strip).paddingRight) || 0);
    const left = Math.max(0, revealScroll({ x: c.offsetLeft - pad, w: c.offsetWidth + 2 * pad }, { x: strip.scrollLeft, w: strip.clientWidth }));
    if (left !== strip.scrollLeft) scrollTo(left);
  }

  // The active tab always shows wholly; which tabs are hidden follows the tabs, also after they grew.
  $effect(() => {
    const id = group.active;
    void tabs.length;
    void tick().then(() => {
      reveal(id);
      measure();
    });
    const later = setTimeout(() => {
      reveal(id);
      measure();
    }, ANIMATION_MS + 10);
    return () => clearTimeout(later);
  });

  // The picture in the gap sits where the gap opens; a gap outside the shown part scrolls into view.
  $effect(() => {
    const at = gap;
    void tabs.length;
    if (!at || !strip) return;
    const widths = cells()
      .filter((c) => c.dataset.tab !== dragged)
      .map((c) => c.offsetWidth);
    const start = Number.parseFloat(getComputedStyle(strip).paddingLeft) || 0;
    gapLeft = widths.slice(0, at.index).reduce((sum, w) => sum + w + TAB_GAP, start);
    const left = revealScroll({ x: gapLeft, w: at.width }, { x: strip.scrollLeft, w: strip.clientWidth });
    if (left !== strip.scrollLeft) scrollTo(left);
  });

  $effect(() => {
    const element = strip;
    if (!element) return;
    // Where it was scrolled last time; the active tab comes into sight after.
    const kept = untrack(() => ws.tabScroll[group.id]);
    if (kept !== undefined) element.scrollLeft = kept;
    // The wheel scrolls the strip sideways, gliding (not passive: the page must not scroll instead).
    const wheel = (event: WheelEvent) => {
      const by = wheelPixels(event, element, true);
      const step = Math.abs(by.x) > Math.abs(by.y) ? by.x : by.y;
      if (step === 0 || element.scrollWidth <= element.clientWidth) return;
      event.preventDefault();
      const from = wheelTarget ?? element.scrollLeft;
      glideTo(Math.max(0, Math.min(element.scrollWidth - element.clientWidth, from + step)));
    };
    element.addEventListener("wheel", wheel, { passive: false });
    // A narrower strip (the list of hidden tabs appeared, the group shrank) keeps the active tab wholly shown.
    const resized =
      typeof ResizeObserver === "function"
        ? new ResizeObserver(() => {
            reveal(group.active);
            measure();
          })
        : null;
    resized?.observe(element);
    // The view brings its tab back into sight on a double click on its title above the content.
    const revealer = (id: string) => {
      if (!group.tabs.includes(id)) return false;
      reveal(id);
      return true;
    };
    ws.tabRevealers.add(revealer);
    return () => {
      element.removeEventListener("wheel", wheel);
      resized?.disconnect();
      ws.tabRevealers.delete(revealer);
      if (gliding !== 0) cancelAnimationFrame(gliding);
      gliding = 0;
    };
  });

  function barTabs(): BarTab[] {
    return tabs.map((t) => ({ id: t.id, pinned: ws.editors.isPinned(t.id), dirty: t.dirty, readOnly: t.readOnly }));
  }

  /** The tab menu for tab `id`: the ⋮ menu for the active tab, the context menu for the clicked one. */
  function menuFor(id: string) {
    const tab = ws.tab(id);
    const opposite = ws.editors.opposite(group.id);
    return tabMenu({
      tab: id,
      tabs: barTabs(),
      reopenable: ws.reopenable,
      preview: tab?.preview ?? false,
      twoGroups: opposite !== null,
      ontology: tab?.target.type === "ontology",
      file: tab?.target.type === "file",
      entity: tab?.target.type === "entity",
      projectWindow: ws.shell !== null,
      maximized: ws.shell?.maximized() ?? null,
      wideTables: ws.wideTables,
      actions: {
        close: (ids) => ws.closeTabs(ids),
        reopen: () => ws.reopenClosed(),
        pin: (on) => ws.editors.pin(id, on),
        split: (side) => ws.duplicateSplit(id, side),
        moveToOpposite: () => {
          const to = ws.editors.opposite(group.id);
          if (to === null) return;
          ws.dropTabHere(id, { type: "move", group: to, index: Number.MAX_SAFE_INTEGER });
        },
        moveToNewWindow: () => {
          const moved = ws.tab(id);
          if (!moved) return;
          void ws.transfer(moved, (sent) => call(commands.openEditorWindow([sent], null)));
        },
        copyIri: () => void ws.copyIri(id),
        copyPath: () => void ws.copyPath(id),
        selectInProject: () => {
          if (tab?.target.type === "ontology") ws.shell?.selectInProject(tab.target.doc);
        },
        selectInEntities: () => {
          if (tab?.target.type === "entity") ws.shell?.selectInEntities(tab.target.iri);
        },
        maximize: () => ws.shell?.toggleMaximized(),
        openPreview: () => ws.openPreview(),
        keepOpen: () => ws.keepOpen(id),
        setWideTables: (mode) => void changeUiSetting({ wideTables: mode }).catch((err) => ws.report(err)),
      },
    });
  }

  const listed = (ids: string[]) =>
    ids.map((id) => ws.tab(id)).filter((t): t is Tab => t !== undefined).map((t) => ({ id: t.id, title: t.title, kind: t.kind }));
  const overflow = $derived(
    overflowMenu(listed(hidden.left), listed(hidden.right), (id) => {
      ws.active = id;
      reveal(id);
    }),
  );
  const hiddenCount = $derived(hidden.left.length + hidden.right.length);
  /** The filter of the axioms an entity editor shows, by the ontology that holds them. */
  const axiomFilter = $derived.by((): MenuEntry[] => {
    const tab = active;
    if (!tab || tab.target.type !== "entity") return [];
    return [...ws.axiomFilterMenu(tab.id), { kind: "separator" }];
  });
  const actions = $derived(active ? [...axiomFilter, ...menuFor(active.id)] : []);

  function onkeydown(event: KeyboardEvent) {
    const buttons = [...(strip?.querySelectorAll<HTMLButtonElement>('[role="tab"]') ?? [])];
    const at = buttons.indexOf(event.target as HTMLButtonElement);
    if (at < 0) return;
    if (event.key === "Delete") {
      event.preventDefault();
      const id = (buttons[at].closest(".etab") as HTMLElement | null)?.dataset.tab;
      if (!id) return;
      ws.closeTab(id);
      void tick().then(() => {
        const left = [...(strip?.querySelectorAll<HTMLButtonElement>('[role="tab"]') ?? [])].filter((b) => b.closest(".etab") !== buttons[at].closest(".etab"));
        left[Math.min(at, left.length - 1)]?.focus();
      });
      return;
    }
    const next = focusStep(buttons.length, at, event.key);
    if (next === null) return;
    event.preventDefault();
    buttons[next].focus();
    const id = (buttons[next].closest(".etab") as HTMLElement | null)?.dataset.tab;
    if (id) reveal(id);
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<nav
  class="etabs"
  aria-label="Editor Tabs"
  ondblclick={(e) => {
    // On the free part of the bar, as on a tab: Maximize Editor.
    if (!(e.target as HTMLElement).closest(".etab, button, .menu-pop")) ws.shell?.toggleMaximized();
  }}
>
  <div class="swrap" class:cut-l={cut.left} class:cut-r={cut.right}>
  <!-- svelte-ignore a11y_interactive_supports_focus -->
  <div
    class="tstrip"
    class:quiet
    role="tablist"
    aria-label="Tabs"
    bind:this={strip}
    use:overlayScroll={{ x: "top", reveal: "hover" }}
    onscroll={measure}
    {onkeydown}
  >
    {#each tabs as tab, i (tab.id)}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div
        class="etab"
        class:dragged={tab.id === dragged}
        class:sep={i > 0 && tab.id !== active?.id && tabs[i - 1].id !== active?.id}
        data-tab={tab.id}
        style:margin-left={gap && rest[i] >= 0 && rest[i] === gap.index ? `${gap.width + TAB_GAP}px` : null}
        animate:glide={{ quiet }}
        in:grow={{ quiet }}
        out:grow={{ quiet }}
        onpointerdown={(e) => {
          if ((e.target as HTMLElement).closest(".tx")) return;
          // A press selects, as in IDEs; it may become a drag.
          if (e.button === 0) ws.pickTab(tab.id);
          ondragtab?.(e, tab.id);
        }}
        onmousedown={(e) => {
          // The middle button scrolls nothing here; it closes on release.
          if (e.button === 1) e.preventDefault();
        }}
        onauxclick={(e) => {
          if (e.button === 1) ws.closeTab(tab.id);
        }}
        ondblclick={(e) => {
          if (!(e.target as HTMLElement).closest(".tx")) ws.shell?.toggleMaximized();
        }}
        oncontextmenu={(e) => {
          e.preventDefault();
          context = { tab: tab.id, left: e.clientX, top: e.clientY };
        }}
      >
        <TabButton
          {tab}
          first={i === 0}
          active={tab.id === active?.id}
          pinned={ws.editors.isPinned(tab.id)}
          onactivate={() => ws.pickTab(tab.id)}
          onclose={() => ws.closeTab(tab.id)}
          onunpin={() => ws.editors.pin(tab.id, false)}
        />
      </div>
    {/each}
    <div class="end" style:width={gap && gap.index >= restCount ? `${gap.width + TAB_GAP}px` : "0px"}></div>
    {#if gap}
      <div class="gap-tab" aria-hidden="true" style:left="{gapLeft}px" style:width="{gap.width}px">
        {#if gap.badge}<span class="kb {gap.badge}">{gap.letter}</span>{/if}
        <span class="gt">{gap.title}</span>
      </div>
    {/if}
  </div>
  <div class="shade l" aria-hidden="true"></div>
  <div class="shade r" aria-hidden="true"></div>
  </div>
  <div class="ttools">
    {#if hiddenCount > 0}
      <Popup entries={overflow} label="Hidden Tabs">
        {#snippet button({ open, toggle })}
          <button
            type="button"
            class="ib sm"
            class:on={open}
            title="Hidden Tabs"
            aria-label="Hidden Tabs"
            aria-haspopup="menu"
            aria-expanded={open}
            onclick={toggle}>{@html icons.caretDown}</button
          >
        {/snippet}
      </Popup>
    {/if}
    {#if active}
      {#if active.target.type !== "file"}
        <ViewToggle tab={active} />
      {/if}
      <Popup entries={actions} label="Tab Actions" width={300}>
        {#snippet button({ open, toggle })}
          <button
            type="button"
            class="ib sm"
            class:on={open}
            title="Tab Actions"
            aria-label="Tab Actions"
            aria-haspopup="menu"
            aria-expanded={open}
            onclick={toggle}>{@html icons.dotsVertical}</button
          >
        {/snippet}
      </Popup>
    {/if}
  </div>
</nav>
{#if context}
  <ContextMenu
    menu={{ entries: menuFor(context.tab), left: context.left, top: context.top, label: "Tab Actions", keyboard: false }}
    minWidth={240}
    onclose={() => (context = null)}
  />
{/if}

<style>
  /* The line the tabs stand on runs along the bottom of the bar, always in the border color. The tabs
     reach the top of the editor; the first one starts at its left edge. */
  .etabs {
    --edge: var(--border);
    flex: none;
    display: flex;
    height: var(--head-height);
    padding: 0 4px 0 0;
    background:
      linear-gradient(var(--edge), var(--edge)) left bottom / 100% 1px no-repeat,
      var(--bg-tabbar);
    border-radius: var(--radius-island) var(--radius-island) 0 0;
  }
  /* The strip with its scroll bar and the shades at its ends. */
  .swrap {
    position: relative;
    flex: 1;
    min-width: 0;
    display: flex;
  }
  /* Tabs that run over vanish into a shade at the end where they are cut off. */
  .shade {
    position: absolute;
    top: 0;
    bottom: 1px;
    width: 16px;
    z-index: 3;
    pointer-events: none;
    opacity: 0;
    transition: opacity 0.15s ease;
  }
  /* In the bar's own color, so that the tabs fade into it. */
  .shade.l {
    left: 0;
    background: linear-gradient(to right, var(--bg-tabbar), transparent);
  }
  .shade.r {
    right: 0;
    background: linear-gradient(to left, var(--bg-tabbar), transparent);
  }
  .cut-l .shade.l,
  .cut-r .shade.r {
    opacity: 1;
  }
  .tstrip {
    position: relative;
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: stretch;
    /* Room for the curve at the right foot of the last tab when it is active. */
    padding: 0 6px 0 0;
    overflow-x: auto;
    overscroll-behavior: none;
    overflow-y: hidden;
  }
  .etab {
    position: relative;
    flex: none;
    cursor: pointer;
    transition: margin-left 150ms ease-out;
  }
  /* Between two inactive tabs: a short line on their border, half as high as the bar; it belongs to the tabs. */
  .etab.sep::before {
    content: "";
    position: absolute;
    left: -0.5px;
    top: 25%;
    height: 50%;
    width: 1px;
    background: var(--separator);
  }
  .etab.dragged {
    overflow: hidden;
  }
  .end {
    flex: none;
    height: 1px;
    transition: width 150ms ease-out;
  }
  .quiet .etab,
  .quiet .end,
  .quiet .gap-tab {
    transition: none;
  }
  /* Where the dragged tab lands: a faint picture of it in the gap, a lighter area without a frame. */
  .gap-tab {
    position: absolute;
    top: 0;
    bottom: 0;
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 0 10px;
    overflow: hidden;
    white-space: nowrap;
    border-radius: var(--radius-control) var(--radius-control) 0 0;
    background: var(--bg-drop);
    color: var(--text-muted);
    font-size: var(--size-ui);
    pointer-events: none;
    transition: left 150ms ease-out;
  }
  .ttools {
    flex: none;
    display: flex;
    align-items: center;
    gap: 2px;
    padding-left: 4px;
  }
</style>
