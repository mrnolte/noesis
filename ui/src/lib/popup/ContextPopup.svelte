<!--
  Window-level context popup, measured within the bounds of the group or tool window of its element, again whenever its
  content changes: it keeps its side of the element and the pointer that is in it. PopupBody renders the reference,
  ProblemArea its diagnostics, the footer the navigation help, and SidePopup what the reference or the quick fix in it
  under the pointer or the keyboard stands for. Escape closes an open menu first, then that preview, then the popup; the
  page keys scroll the preview while it is longer than it shows.
-->
<script lang="ts">
  import { onDestroy, untrack } from "svelte";
  import { overlayScroll } from "../scroll/overlay";
  import { answerFor, cachedAnswer, invalidateAnswers, type Answer } from "./answers";
  import { Requests } from "../async/requests";
  import type { Hover } from "./hover.svelte";
  import { CONTEXT, holding, inside, place, widths, type Placed } from "./layout";
  import PopupBody from "./PopupBody.svelte";
  import SidePopup from "./SidePopup.svelte";
  import { popupOpenAt } from "./tooltip";
  import ProblemArea from "../problems/ProblemArea.svelte";
  import { composing } from "../shell/keys";
  import type { Workspace } from "../shell/workspace.svelte";
  import { t } from "../i18n/i18n.svelte";

  let { hover, revision, tagClass, onerror, ws }: { hover: Hover; revision: number; tagClass: (doc: number) => string; onerror?: (error: unknown) => void; ws?: Workspace } = $props();

  /** The diagnostics at the element, when the window can act on them. */
  const problems = $derived(ws ? (hover.target?.problems ?? []) : []);

  // A pinned popup closes on a click elsewhere; Esc closes it from inside.
  $effect(() => {
    if (!hover.pinned) return;
    // Strokes jump on pointerdown, bulbs open on click. A second press leaves the popup and its focus alone.
    const press = (event: MouseEvent) => {
      const at = event.target as Element;
      if (event.button === 0 && hover.atOrigin(at)) {
        event.preventDefault();
        event.stopPropagation();
      } else if (event.type === "pointerdown" && !popup?.contains(at) && !at.closest?.("[data-beside]")) hover.hide();
    };
    document.addEventListener("pointerdown", press, true);
    document.addEventListener("click", press, true);
    return () => {
      document.removeEventListener("pointerdown", press, true);
      document.removeEventListener("click", press, true);
    };
  });

  let answer: Answer | null = $state(null);
  let popup: HTMLDivElement | undefined = $state();
  let scroller: HTMLDivElement | undefined = $state();
  let side: SidePopup | undefined = $state();
  /** Everything in it, as high as it is. */
  let content: HTMLDivElement | undefined = $state();
  let placed: Placed = $state({ left: -10000, top: -10000, maxHeight: 420, maxWidth: 560, minWidth: 320 });
  /** The answers asked for what the popup shows: only the one for its target and revision now counts. */
  const loads = new Requests();
  onDestroy(() => loads.end());
  async function refresh(address: string) {
    try {
      if (!(await ws?.webFetches.refresh(address))) return;
      invalidateAnswers();
      const target = hover.target;
      if (target) {
        const ticket = loads.next();
        const next = await answerFor(target, revision);
        if (ticket.current) answer = next;
      }
    } catch (error) { onerror?.(error); }
  }

  const REFERENCES = "[data-ref],[data-href],[data-doc],[data-import],[data-ns]";

  // Mark every reference to the displayed subject, including references inside annotations and axioms; in a pinned popup
  // Tab reaches the others.
  function markReferences(node: HTMLElement, given: { answer: Answer; pinned: boolean }) {
    let { answer: current, pinned } = given;
    const mark = () => {
      const iri = current.type === "none" ? null : current.type === "planned" ? current.entity.iri : current.type === "doc" ? current.view.ontology_iri : current.type === "namespace" ? current.view.namespace : current.view.iri;
      const doc = current.type === "doc" ? current.view.doc.id : current.type === "import" ? current.view.doc?.id : undefined;
      node.querySelectorAll<HTMLElement>(REFERENCES).forEach((element) => {
        const self = (iri != null && (element.dataset.ref === iri || element.dataset.href === iri)) ||
          (doc !== undefined && element.dataset.doc === String(doc));
        element.classList.toggle("pop-self", self);
        if (pinned && !self) {
          element.tabIndex = 0;
          // It shows what it stands for here; only Ctrl/Cmd leaves the popup.
          element.setAttribute("role", "button");
        } else {
          element.removeAttribute("tabindex");
          element.removeAttribute("role");
        }
      });
    };
    const observer = new MutationObserver(mark);
    observer.observe(node, { childList: true, subtree: true });
    queueMicrotask(mark);
    return {
      update(next: typeof given) {
        ({ answer: current, pinned } = next);
        queueMicrotask(mark);
      },
      destroy() {
        observer.disconnect();
      },
    };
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

  /** The pointer over the popup, to stay in it when it changes: where it was before the change, whose content may already
   *  end above it. */
  let pointer: { x: number; y: number } | null = null;
  const pointed = (event: PointerEvent) => (pointer = { x: event.clientX, y: event.clientY });
  /** The side of the element `rect` it took at first: content that changes later does not move it over the element. */
  let kept: { rect: DOMRect; side: "below" | "above" } | null = null;
  /** What it was measured with last: other content begins at its top, more of the same stays where it was scrolled. */
  let measured: { target: unknown; answer: unknown } = { target: null, answer: null };

  // Measured with the widths it may take, then placed; the natural size is measured without a limit of the height, and
  // at the left edge, as the right one would narrow it.
  function measure() {
    const { rect } = hover;
    if (!rect || !popup || !scroller) return;
    const area = inside(hover.bounds, window.innerWidth, window.innerHeight);
    if (kept?.rect !== rect) {
      kept = null;
      pointer = null;
    }
    if (measured.answer !== answer) {
      if (measured.target !== hover.target) scroller.scrollTop = 0;
      measured = { target: hover.target, answer };
    }
    const scrolled = scroller.scrollTop;
    const width = widths(area);
    popup.style.left = "0px";
    popup.style.maxWidth = `${width.maxWidth}px`;
    popup.style.minWidth = `${width.minWidth}px`;
    popup.style.maxHeight = "none";
    const size = { width: popup.offsetWidth, height: popup.offsetHeight };
    let next = place(rect, area, size.width, size.height, { ...CONTEXT, prefer: kept?.side, keep: kept !== null });
    kept ??= { rect, side: next.top >= rect.bottom ? "below" : "above" };
    if (pointer) next = holding(next, size, pointer, rect, area);
    // The style directives below set the same values; set here too, as they skip a value that did not change.
    popup.style.left = `${next.left}px`;
    popup.style.top = `${next.top}px`;
    popup.style.maxHeight = `${next.maxHeight}px`;
    popup.style.maxWidth = `${next.maxWidth}px`;
    popup.style.minWidth = `${next.minWidth}px`;
    scroller.scrollTop = scrolled;
    placed = next;
  }

  $effect(() => {
    void hover.rect;
    void answer;
    void popup;
    untrack(measure);
    // The keys go on in a pinned popup whose content went with the reference that was chosen in it.
    if (hover.pinned && hover.swapped && scroller && (document.activeElement === null || document.activeElement === document.body)) scroller.focus({ preventScroll: true });
  });

  // Content that comes or goes later: problems, more fixes, an option of what they show.
  $effect(() => {
    if (!content || typeof ResizeObserver !== "function") return;
    const observer = new ResizeObserver(measure);
    observer.observe(content);
    return () => observer.disconnect();
  });

  $effect(() => (popup && hover.element ? popupOpenAt(hover.element) : undefined));

  /** Whether a menu of the popup is open: Escape is its own. */
  const menuOpen = () => popup?.querySelector('[role="menu"]') != null;

  // Seen before the page: a popup that only the pointer keeps open closes, and the key does what it does without it.
  function onescape(event: KeyboardEvent) {
    if (event.key === "Escape" && hover.target && !hover.pinned && !composing(event) && !menuOpen()) hover.hide();
  }

  /** Escape and the page keys in a pinned popup, or with the focus nowhere: they are first those of the preview. */
  function onpinnedkey(event: KeyboardEvent) {
    if (!hover.pinned || event.defaultPrevented || composing(event) || menuOpen()) return;
    const active = document.activeElement;
    if (active !== null && active !== document.body && !popup?.contains(active)) return;
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      if (side?.shows()) hover.beside.leave();
      else hover.hide();
    } else if ((event.key === "PageDown" || event.key === "PageUp") && side?.page(event.key === "PageDown" ? 1 : -1)) {
      event.preventDefault();
    }
  }

  /** Enter on a reference is a click on it: here, or in its tab with Ctrl/Cmd. Space presses it as any button. With Alt or
   *  Shift the keys are actions of the window. */
  function onkeydown(event: KeyboardEvent) {
    const at = event.target;
    if ((event.key !== "Enter" && event.key !== " ") || event.altKey || event.shiftKey || event.defaultPrevented || event.repeat || !(at instanceof HTMLElement) || !at.matches(REFERENCES)) return;
    // Space on a real button clicks by itself.
    if (event.key === " " && at.getAttribute("role") !== "button") return;
    event.preventDefault();
    event.stopPropagation();
    at.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true, ctrlKey: event.ctrlKey, metaKey: event.metaKey }));
  }
</script>

<svelte:window onkeydowncapture={onescape} onresize={() => hover.resized()} />
<svelte:document onkeydown={onpinnedkey} />

{#if hover.target && answer}
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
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
    onpointerenter={() => hover.enterPopup()}
    onpointerleave={() => {
      pointer = null;
      hover.leavePopup();
    }}
    onpointermove={pointed}
    onpointerdowncapture={() => hover.pressed()}
    {onkeydown}
  >
    <div class="gpop-s" tabindex="-1" bind:this={scroller} use:overlayScroll use:markReferences={{ answer, pinned: hover.pinned }}>
      <div class="gpop-c" bind:this={content}>
        {#if hover.history.length > 0}
          <button class="back" type="button" onclick={() => hover.back()}>{t("popup-back")}</button>
        {/if}
        {#if ws && problems.length > 0}
          {#key problems.join(" ")}
            <ProblemArea {ws} ids={problems} {revision} pinned={hover.pinned} pinnings={hover.pinnings} position={hover.position} asked={hover.pinned && hover.position === null} keyed={hover.keyed} beside={hover.beside} onclose={() => hover.hide()} />
          {/key}
        {/if}
        {#key answer}
          <PopupBody {answer} {tagClass} onrefresh={ws ? refresh : undefined} fetching={(address) => ws?.webFetches.has(address) ?? false} />
        {/key}
        {#if answer.type !== "none"}
          <div class="pop-f">{hover.click ? t("popup-click-opens") : t("popup-click-shows")}</div>
        {/if}
      </div>
    </div>
  </div>
  <SidePopup
    bind:this={side}
    target={hover.beside.target}
    row={hover.beside.row}
    list={popup}
    at={placed}
    {revision}
    {tagClass}
    hold={{
      enter: () => {
        hover.beside.stay();
        hover.enterPopup();
      },
      leave: () => {
        hover.beside.leaving();
        hover.leavePopup();
      },
    }}
  />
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
    outline: none;
  }
  /* The margins of the content count to its height. */
  .gpop-c {
    display: flow-root;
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
