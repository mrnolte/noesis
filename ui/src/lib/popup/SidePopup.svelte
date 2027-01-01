<!--
  What a row stands for, beside its list or popup on the side with more room: a reference with its PopupBody, or what a
  quick fix changes. Beside a list it only shows. Beside a popup (`hold`) the pointer may go into it, to scroll or to
  click a reference; without room there it stands over the popup, off its row, and lets the pointer through. It stays at
  its row when that scrolls, and is told as the description of it.
-->
<script lang="ts">
  import { onDestroy, untrack } from "svelte";
  import { commands, type QuickFixPreview } from "../api/bindings";
  import { call } from "../api/core";
  import { Requests } from "../async/requests";
  import ChangeShown from "../problems/ChangeShown.svelte";
  import { overlayScroll } from "../scroll/overlay";
  import { answerFor, cachedAnswer, type Answer } from "./answers";
  import { irisInPreview, withNames } from "../names.svelte";
  import { inside, placeBeside, placeSide, type Placed } from "./layout";
  import PopupBody from "./PopupBody.svelte";
  import { portal } from "./portal";
  import { type Beside, popupContext } from "./side.svelte";
  import { popupOpenAt } from "./tooltip";

  const context = popupContext();
  const id = $props.id();
  let {
    target,
    list,
    row,
    at,
    revision = context.revision(),
    tagClass = context.tagClass,
    hold,
  }: {
    target: Beside | null;
    /** The list or popup it stands beside. */
    list: HTMLElement | undefined;
    row: HTMLElement | null;
    /** Where `list` stands, if it moves. */
    at?: Placed;
    revision?: number;
    tagClass?: (doc: number) => string;
    /** Beside a popup: the pointer came into the preview, or left it. */
    hold?: { enter: () => void; leave: () => void };
  } = $props();

  type Shown = Answer | { type: "change"; preview: QuickFixPreview };
  let answer: Shown | null = $state.raw(null);
  let popup: HTMLDivElement | undefined = $state();
  let scroller: HTMLDivElement | undefined = $state();
  let placed: (Placed & { over?: boolean }) | null = $state(null);

  /** Only the answer for the target and revision shown now counts. */
  const loads = new Requests();
  onDestroy(() => loads.end());

  $effect(() => {
    const shown = target;
    const now = revision;
    const ticket = loads.next();
    const cached = shown && shown.type !== "change" ? cachedAnswer(shown, now) : null;
    answer = cached;
    if (!shown || cached) return;
    const asked: Promise<Shown> =
      shown.type === "change" ? withNames(call(commands.previewQuickFix(shown.id, shown.key, null)), irisInPreview).then((preview) => ({ type: "change", preview })) : answerFor(shown, now);
    // Nobody asked for anything: a failure shows nothing and says nothing.
    void asked
      .then((next) => {
        if (ticket.current) answer = next;
      })
      .catch(() => {});
  });

  $effect(() => (popup && row ? popupOpenAt(row) : undefined));

  /** Whether it is to be seen: its answer may still come, or never. */
  export function shows(): boolean {
    return popup != null;
  }

  /** Scrolls what shows by a page, down or up (`-1`); `false` if there is nothing to scroll. */
  export function page(by: 1 | -1): boolean {
    if (!scroller || scroller.scrollHeight <= scroller.clientHeight) return false;
    // The last line stays in sight, as when a page scrolls.
    scroller.scrollTop += by * Math.max(LINE, scroller.clientHeight - LINE);
    return true;
  }
  const LINE = 24;

  /** Where the row is to be seen: scrolled out of its list, at the edge of that. */
  function rowIn(list: DOMRect, row: DOMRect): DOMRect {
    const within = (y: number) => Math.max(list.top, Math.min(list.bottom, y));
    return new DOMRect(row.left, within(row.top), row.width, within(row.bottom) - within(row.top));
  }

  /** What it was measured with last: other content begins at its top, the same stays where it was scrolled. */
  let measured: { target: unknown; answer: unknown } = { target: null, answer: null };

  function put() {
    if (!popup || !scroller || !list || !row) return;
    if (measured.answer !== answer) {
      if (measured.target !== target) scroller.scrollTop = 0;
      measured = { target, answer };
    }
    const scrolled = scroller.scrollTop;
    const area = inside(null, window.innerWidth, window.innerHeight);
    // Its natural size, which the place it had would narrow at the right edge.
    popup.style.left = "0px";
    popup.style.minWidth = "0";
    popup.style.maxWidth = "560px";
    popup.style.maxHeight = "none";
    const size = [popup.offsetWidth, popup.offsetHeight] as const;
    const beside = list.getBoundingClientRect();
    const rect = rowIn(beside, row.getBoundingClientRect());
    const next = hold ? placeBeside(beside, rect, area, ...size) : placeSide(beside, rect.top, area, ...size);
    // The style directives below skip a value that did not change.
    popup.style.left = `${next.left}px`;
    popup.style.top = `${next.top}px`;
    popup.style.minWidth = `${next.minWidth}px`;
    popup.style.maxWidth = `${next.maxWidth}px`;
    popup.style.maxHeight = `${next.maxHeight}px`;
    scroller.scrollTop = scrolled;
    placed = next;
  }

  $effect(() => {
    void answer;
    void at;
    void popup;
    void list;
    void row;
    untrack(put);
  });

  $effect(() => {
    if (!popup) return;
    const own = popup;
    const scrolled = (event: Event) => {
      // Not for its own content, which moves nothing.
      if (event.target instanceof Node && !own.contains(event.target) && event.target.contains(row)) put();
    };
    document.addEventListener("scroll", scrolled, true);
    return () => document.removeEventListener("scroll", scrolled, true);
  });

  $effect(() => {
    const described = row;
    if (!popup || !hold || !described) return;
    described.setAttribute("aria-describedby", id);
    return () => described.removeAttribute("aria-describedby");
  });
</script>

{#if target && answer}
  <div
    bind:this={popup}
    {id}
    class="spop pop-frame"
    class:held={hold !== undefined && !placed?.over}
    role="tooltip"
    data-popup
    data-beside={hold ? "" : undefined}
    use:portal
    style:left="{placed?.left ?? -10000}px"
    style:top="{placed?.top ?? -10000}px"
    style:min-width="{placed?.minWidth ?? 320}px"
    style:max-width="{placed?.maxWidth ?? 560}px"
    style:max-height="{placed?.maxHeight ?? 420}px"
    onpointerenter={() => hold?.enter()}
    onpointerleave={() => hold?.leave()}
  >
    <div class="spop-s" bind:this={scroller} use:overlayScroll>
      {#key answer}
        {#if answer.type === "change"}
          <div class="change"><ChangeShown preview={answer.preview} /></div>
        {:else}
          <PopupBody {answer} {tagClass} />
        {/if}
      {/key}
    </div>
  </div>
{/if}

<style>
  .spop {
    z-index: calc(var(--z-context) + 1);
    pointer-events: none;
  }
  .spop.held {
    pointer-events: auto;
  }
  .spop-s {
    min-height: 0;
    overflow: auto;
    overscroll-behavior: none;
    padding-bottom: 4px;
  }
  .spop-s:has(> .change) {
    background: var(--bg-popup-problem);
  }
  .change {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 8px 8px 4px;
  }
</style>
