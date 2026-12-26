<!-- The newest three notification popups, oldest on top. Hover pauses info expiry; errors and warnings stay. More opens history. -->
<script lang="ts">
  import { icons } from "../icons";
  import { severityName, severityOf } from "../problems/severity";
  import { MAX_BALLOONS, type Notification, type Notifications } from "./notifications.svelte";
  import { t, worded } from "../i18n/i18n.svelte";

  let { notifications, onmore }: { notifications: Notifications; onmore?: () => void } = $props();

  const balloons = $derived(notifications.balloons);
  /** The newest few, oldest of them on top. */
  const shown = $derived(balloons.slice(0, MAX_BALLOONS).reverse());
  const more = $derived(balloons.length - shown.length);

  /** Holds `id` while the pointer is on its popup. The hold ends with the popup too: pushed out by newer ones or
   *  unmounted, it gets no `mouseleave`. */
  function holding(element: HTMLElement, id: number) {
    let held = false;
    const set = (on: boolean) => {
      if (held === on) return;
      held = on;
      notifications.hold(id, on);
    };
    const enter = () => set(true);
    const leave = () => set(false);
    element.addEventListener("mouseenter", enter);
    element.addEventListener("mouseleave", leave);
    return {
      destroy() {
        element.removeEventListener("mouseenter", enter);
        element.removeEventListener("mouseleave", leave);
        set(false);
      },
    };
  }

  function icon(n: Notification): string {
    return n.kind === "info" ? icons.info : n.kind === "error" ? icons.warningCircle : icons.warning;
  }
</script>

{#if shown.length > 0}
  <div class="balloons" role="region" aria-label={t("tool-notifications")} data-over-modal>
    {#if more > 0}
      <button type="button" class="more" onclick={() => onmore?.()}>{t("popup-more", { count: more })}</button>
    {/if}
    {#each shown as n (n.id)}
      <div
        class="balloon {n.kind}"
        role={n.kind === "info" ? "status" : "alert"}
        use:holding={n.id}
      >
        <span class="ic" role="img" aria-label={severityName(severityOf(n.kind))}>{@html icon(n)}</span>
        <div class="body">
          <div class="text">
            {worded(n.text)}{#if n.count > 1}<span class="count" title={t("notify-times", { count: n.count })}>×{n.count}</span>{/if}
          </div>
          {#if n.actions.length > 0}
            <div class="actions">
              {#each n.actions as action, i (i)}
                <button type="button" class="act" class:fix={i === 0 && !action.secondary} onclick={() => notifications.run(n.id, action)}>{worded(action.label)}</button>
              {/each}
            </div>
          {/if}
        </div>
        <button type="button" class="ib sm close" title={t("button-close")} aria-label={t("button-close")} onclick={() => notifications.dismiss(n.id)}>{@html icons.x}</button>
      </div>
    {/each}
  </div>
{/if}

<style>
  .balloons {
    position: fixed;
    left: 12px;
    /* Above the status bar. */
    bottom: 36px;
    z-index: var(--z-balloon);
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 6px;
    width: min(380px, calc(100vw - 24px));
    pointer-events: none;
  }
  .balloon,
  .more {
    pointer-events: auto;
  }
  .balloon {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    width: 100%;
    box-sizing: border-box;
    padding: 8px 6px 8px 10px;
    background: var(--bg-popup);
    border: 1px solid var(--border-popup);
    border-radius: var(--radius-popup);
    box-shadow: var(--shadow-menu);
    color: var(--text);
    font-size: var(--size-ui);
    line-height: 18px;
  }
  .ic {
    display: inline-flex;
    flex: none;
    margin-top: 1px;
    color: var(--info-text);
  }
  .warning .ic {
    color: var(--warning);
  }
  .error .ic {
    color: var(--error);
  }
  .ic :global(svg) {
    width: 16px;
    height: 16px;
  }
  .body {
    flex: 1;
    min-width: 0;
  }
  .text {
    overflow-wrap: anywhere;
    display: -webkit-box;
    -webkit-line-clamp: 5;
    line-clamp: 5;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .count {
    margin-left: 6px;
    padding: 0 5px;
    border-radius: var(--radius-pill);
    background: var(--hover-tint);
    color: var(--text-muted);
    font-size: var(--size-badge);
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 12px;
    margin-top: 4px;
  }
  .act {
    padding: 0;
    border: 0;
    background: none;
    color: var(--text-muted);
    cursor: pointer;
    font-size: var(--size-mono);
  }
  .act.fix {
    color: var(--link);
  }
  .act:hover {
    text-decoration: underline;
  }
  .close {
    margin-top: -3px;
  }
  .more {
    padding: 2px 8px;
    border: 1px solid var(--border-popup);
    border-radius: var(--radius-control);
    background: var(--bg-popup);
    color: var(--link);
    font-size: var(--size-list);
    cursor: pointer;
  }
</style>
