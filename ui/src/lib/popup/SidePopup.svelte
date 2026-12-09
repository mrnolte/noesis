<!-- Read-only PopupBody beside a list entry, on the side with more room. -->
<script lang="ts">
  import { onDestroy } from "svelte";
  import { Requests } from "../async/requests";
  import { overlayScroll } from "../scroll/overlay";
  import { answerFor, cachedAnswer, type Answer } from "./answers";
  import type { HoverTarget } from "./hover.svelte";
  import { inside, placeSide, type Placed } from "./layout";
  import PopupBody from "./PopupBody.svelte";
  import { portal } from "./portal";
  import { popupContext } from "./side.svelte";

  let { target, list, row }: { target: HoverTarget | null; list: HTMLElement | undefined; row: HTMLElement | null } = $props();

  const context = popupContext();
  let answer: Answer | null = $state(null);
  let popup: HTMLDivElement | undefined = $state();
  let placed: (Placed & { right: boolean }) | null = $state(null);

  /** Only the answer for the target and revision shown now counts. */
  const loads = new Requests();
  onDestroy(() => loads.end());

  $effect(() => {
    const shown = target;
    const ticket = loads.next();
    if (!shown) {
      answer = null;
      return;
    }
    const revision = context.revision();
    const cached = cachedAnswer(shown, revision);
    answer = cached;
    if (cached) return;
    void answerFor(shown, revision)
      .then((next) => {
        if (ticket.current) answer = next;
      })
      .catch(() => {});
  });

  $effect(() => {
    void answer;
    if (!popup || !list || !row) return;
    const area = inside(null, window.innerWidth, window.innerHeight);
    popup.style.maxHeight = "none";
    const next = placeSide(list.getBoundingClientRect(), row.getBoundingClientRect().top, area, popup.offsetWidth, popup.offsetHeight);
    popup.style.maxHeight = `${next.maxHeight}px`;
    placed = next;
  });
</script>

{#if target && answer}
  <div
    bind:this={popup}
    class="spop pop-frame"
    role="tooltip"
    data-popup
    use:portal
    style:left="{placed?.left ?? -10000}px"
    style:top="{placed?.top ?? -10000}px"
    style:min-width="{placed?.minWidth ?? 320}px"
    style:max-width="{placed?.maxWidth ?? 560}px"
    style:max-height="{placed?.maxHeight ?? 420}px"
  >
    <div class="spop-s" use:overlayScroll>
      {#key answer}
        <PopupBody {answer} tagClass={context.tagClass} />
      {/key}
    </div>
  </div>
{/if}

<style>
  .spop {
    z-index: calc(var(--z-context) + 1);
    pointer-events: none;
  }
  .spop-s {
    min-height: 0;
    overflow: auto;
    overscroll-behavior: none;
    padding-bottom: 4px;
  }
</style>
