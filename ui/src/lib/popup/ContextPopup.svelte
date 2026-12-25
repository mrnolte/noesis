<!--
  Window-level context popup: measured within the
  anchor's group/tool bounds; swapped targets retain the box and Back history.
  PopupBody renders the reference, ProblemArea its diagnostics, and the footer navigation help.
-->
<script lang="ts">
  import { onDestroy } from "svelte";
  import { overlayScroll } from "../scroll/overlay";
  import { answerFor, cachedAnswer, invalidateAnswers, type Answer } from "./answers";
  import { commands } from "../api/bindings";
  import { call } from "../api/core";
  import { Requests } from "../async/requests";
  import type { Hover } from "./hover.svelte";
  import { inside, place, placeSwapped, widths, type Placed } from "./layout";
  import PopupBody from "./PopupBody.svelte";
  import ProblemArea from "../problems/ProblemArea.svelte";
  import type { Workspace } from "../shell/workspace.svelte";
  import { t } from "../i18n/i18n.svelte";

  let { hover, revision, tagClass, onerror, ws }: { hover: Hover; revision: number; tagClass: (doc: number) => string; onerror?: (error: unknown) => void; ws?: Workspace } = $props();

  /** The diagnostics at the element, when the window can act on them. */
  const problems = $derived(ws ? (hover.target?.problems ?? []) : []);

  // A pinned popup closes on a click elsewhere; Esc closes it from inside.
  $effect(() => {
    if (!hover.pinned) return;
    const down = (event: PointerEvent) => {
      if (!popup?.contains(event.target as Node)) hover.hide();
    };
    document.addEventListener("pointerdown", down, true);
    return () => document.removeEventListener("pointerdown", down, true);
  });

  let answer: Answer | null = $state(null);
  let popup: HTMLDivElement | undefined = $state();
  let placed: Placed = $state({ left: -10000, top: -10000, maxHeight: 420, maxWidth: 560, minWidth: 320 });
  /** The answers asked for what the popup shows: only the one for its target and revision now counts. */
  const loads = new Requests();
  onDestroy(() => loads.end());
  let refreshing = $state(false);
  async function refresh(address: string) {
    if (refreshing) return;
    refreshing = true;
    try {
      await call(commands.refreshImport(address));
      invalidateAnswers();
      const target = hover.target;
      if (target) {
        const ticket = loads.next();
        const next = await answerFor(target, revision);
        if (ticket.current) answer = next;
      }
    } catch (error) { onerror?.(error); }
    finally { refreshing = false; }
  }

  // Mark every reference to the displayed subject, including references inside annotations and axioms.
  function markSubject(node: HTMLElement, shown: Answer) {
    let current = shown;
    const mark = () => {
      if (current.type === "none") return;
      const iri = current.type === "planned" ? current.entity.iri : current.type === "doc" ? current.view.ontology_iri : current.type === "namespace" ? current.view.namespace : current.view.iri;
      const doc = current.type === "doc" ? current.view.doc.id : current.type === "import" ? current.view.doc?.id : undefined;
      node.querySelectorAll<HTMLElement>("[data-ref],[data-href],[data-doc]").forEach((element) => {
        const self = (iri != null && (element.dataset.ref === iri || element.dataset.href === iri)) ||
          (doc !== undefined && element.dataset.doc === String(doc));
        element.classList.toggle("pop-self", self);
      });
    };
    const observer = new MutationObserver(mark);
    observer.observe(node, { childList: true, subtree: true });
    queueMicrotask(mark);
    return { update(next: Answer) { current = next; queueMicrotask(mark); }, destroy() { observer.disconnect(); } };
  }

  $effect(() => {
    const target = hover.target;
    const ticket = loads.next();
    if (!target) {
      answer = null;
      return;
    }
    const cached = cachedAnswer(target, revision);
    if (cached) {
      answer = cached;
      return;
    }
    // A swapped popup keeps showing the old content until the new one is there.
    if (!hover.swapped) answer = null;
    void answerFor(target, revision)
      .then((next) => {
        if (ticket.current) answer = next;
      })
      .catch(() => {
        if (ticket.current) hover.hide();
      });
  });

  // Measured with the widths it may take, then placed; the natural height is measured without a height limit.
  $effect(() => {
    const rect = hover.rect;
    const swapped = hover.swapped;
    void answer;
    if (!rect || !popup) return;
    const area = inside(hover.bounds, window.innerWidth, window.innerHeight);
    const width = swapped ? { minWidth: swapped.width, maxWidth: swapped.width } : widths(area);
    popup.style.maxWidth = `${width.maxWidth}px`;
    popup.style.minWidth = `${width.minWidth}px`;
    popup.style.maxHeight = "none";
    popup.style.minHeight = "0";
    const height = popup.offsetHeight;
    const natural = popup.offsetWidth;
    const next = swapped ? placeSwapped(swapped) : place(rect, area, natural, height);
    // The style directives below set the same values; set here too, as they skip a value that did not change.
    popup.style.maxHeight = `${next.maxHeight}px`;
    popup.style.maxWidth = `${next.maxWidth}px`;
    popup.style.minWidth = `${next.minWidth}px`;
    popup.style.minHeight = `${next.minHeight ?? 0}px`;
    placed = next;
  });
</script>

{#if hover.target && answer}
  <div
    bind:this={popup}
    class="gpop pop-frame"
    class:ctrl={hover.ctrl}
    role="tooltip"
    data-popup
    style:left="{placed.left}px"
    style:top="{placed.top}px"
    style:min-width="{placed.minWidth}px"
    style:max-width="{placed.maxWidth}px"
    style:max-height="{placed.maxHeight}px"
    style:min-height="{placed.minHeight ?? 0}px"
    onpointerenter={() => hover.enterPopup()}
    onpointerleave={() => hover.leavePopup()}
  >
    <div class="gpop-s" use:overlayScroll use:markSubject={answer}>
      {#if hover.history.length > 0}
        <button class="back" type="button" onclick={() => hover.back()}>{t("popup-back")}</button>
      {/if}
      {#if ws && problems.length > 0}
        {#key problems.join(" ")}
          <ProblemArea {ws} ids={problems} {revision} pinned={hover.pinned} position={hover.position} onclose={() => hover.hide()} />
        {/key}
      {/if}
      {#key answer}
        <PopupBody {answer} {tagClass} onrefresh={refresh} {refreshing} />
      {/key}
      {#if answer.type !== "none"}
        <div class="pop-f">{hover.click ? t("popup-click-opens") : t("popup-click-shows")}</div>
      {/if}
    </div>
  </div>
{/if}

<style>
  .gpop {
    /* Above dialogs, so that references in a dialog show theirs; below menus. */
    z-index: var(--z-context);
  }
  .gpop-s {
    min-height: 0;
    overflow: auto;
    overscroll-behavior: none;
  }
  .back {
    display: block;
    margin: 6px 0 -4px 8px;
    padding: 1px 6px;
    border: 0;
    border-radius: var(--radius-control);
    background: none;
    font: inherit;
    font-size: var(--size-small);
    color: var(--link);
    cursor: pointer;
  }
  .back:hover {
    background: var(--hover-tint);
  }
  .pop-f {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 6px 12px;
    border-top: 1px solid var(--separator);
    font-size: var(--size-small);
    color: var(--text-faint);
  }
</style>
