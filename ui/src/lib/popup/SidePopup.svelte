<!--
  What a row stands for, beside its list or popup on the side with more room: a reference with its PopupBody, or what a
  quick fix changes. Beside a list it only shows. Beside a popup (`hold`) the pointer may go into it, to scroll or to
  click a reference; without room there it stands over the popup, off its row, and lets the pointer through.
-->
<script lang="ts">
  import { onDestroy } from "svelte";
  import { commands, type QuickFixPreview } from "../api/bindings";
  import { call } from "../api/core";
  import { Requests } from "../async/requests";
  import ChangeShown from "../problems/ChangeShown.svelte";
  import { overlayScroll } from "../scroll/overlay";
  import { answerFor, cachedAnswer, type Answer } from "./answers";
  import { inside, placeBeside, placeSide, type Placed } from "./layout";
  import PopupBody from "./PopupBody.svelte";
  import { portal } from "./portal";
  import { type Beside, popupContext } from "./side.svelte";

  const context = popupContext();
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
      shown.type === "change" ? call(commands.previewQuickFix(shown.id, shown.key, null)).then((preview) => ({ type: "change", preview })) : answerFor(shown, now);
    // Nobody asked for anything: a failure shows nothing and says nothing.
    void asked
      .then((next) => {
        if (ticket.current) answer = next;
      })
      .catch(() => {});
  });

  $effect(() => {
    void answer;
    void at;
    if (!popup || !list || !row) return;
    const area = inside(null, window.innerWidth, window.innerHeight);
    // Its natural size, which the place it had would narrow at the right edge.
    popup.style.left = "0px";
    popup.style.minWidth = "0";
    popup.style.maxWidth = "560px";
    popup.style.maxHeight = "none";
    const size = [popup.offsetWidth, popup.offsetHeight] as const;
    const next = hold ? placeBeside(list.getBoundingClientRect(), row.getBoundingClientRect(), area, ...size) : placeSide(list.getBoundingClientRect(), row.getBoundingClientRect().top, area, ...size);
    // The style directives below skip a value that did not change.
    popup.style.left = `${next.left}px`;
    popup.style.top = `${next.top}px`;
    popup.style.minWidth = `${next.minWidth}px`;
    popup.style.maxWidth = `${next.maxWidth}px`;
    popup.style.maxHeight = `${next.maxHeight}px`;
    placed = next;
  });
</script>

{#if target && answer}
  <div
    bind:this={popup}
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
    <div class="spop-s" use:overlayScroll>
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
