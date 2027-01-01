<!--
  Window-local notification history, newest first. Mounting marks the history read;
  the head counts retained entries. Actions and Clear All share the notification store with balloons.
-->
<script lang="ts">
  import { icons } from "../icons";
  import { severityName, severityOf } from "../problems/severity";
  import type { Notification } from "../shell/notifications.svelte";
  import type { Workspace } from "../shell/workspace.svelte";
  import type { ToolLayout } from "./layout.svelte";
  import ToolWindow from "./ToolWindow.svelte";
  import { region, t, worded } from "../i18n/i18n.svelte";

  let { ws, layout }: { ws: Workspace; layout: ToolLayout } = $props();

  const notifications = $derived(ws.notifications);
  const list = $derived(notifications.named);

  // Shown: read.
  $effect(() => {
    if (list.some((n) => !n.read)) notifications.markRead();
  });

  function time(ms: number): string {
    return new Date(ms).toLocaleTimeString(region(), { hour: "2-digit", minute: "2-digit", second: "2-digit" });
  }

  function icon(n: Notification): string {
    return n.kind === "info" ? icons.info : n.kind === "error" ? icons.warningCircle : icons.warning;
  }
</script>

<ToolWindow id="notifications" title={t("tool-notifications")} {layout} count={list.length > 0 ? list.length : null}>
  {#snippet tools()}
    <button type="button" class="ib sm" aria-label={t("button-clear-all")} title={t("button-clear-all")} disabled={list.length === 0} onclick={() => notifications.clear()}
      >{@html icons.trash}</button
    >
  {/snippet}
  {#if list.length === 0}
    <div class="empty">{t("notifications-none")}</div>
  {:else}
    <ul class="list" aria-label={t("tool-notifications")}>
      {#each list as n (n.id)}
        <li class="item {n.kind}">
          <span class="ic" role="img" aria-label={severityName(severityOf(n.kind))}>{@html icon(n)}</span>
          <div class="body">
            <div class="text">{worded(n.text)}{#if n.count > 1}<span class="count">×{n.count}</span>{/if}</div>
            <div class="meta">
              <span class="time">{time(n.time)}</span>
              {#each n.actions as action, i (i)}
                <button type="button" class="act" class:fix={i === 0 && !action.secondary} onclick={() => notifications.run(n.id, action)}>{worded(action.label)}</button>
              {/each}
            </div>
          </div>
        </li>
      {/each}
    </ul>
  {/if}
</ToolWindow>

<style>
  .empty {
    padding: 16px;
    color: var(--text-faint);
    text-align: center;
  }
  .list {
    list-style: none;
    margin: 0;
    padding: 4px 0;
    overflow: auto;
    overscroll-behavior: none;
    min-height: 0;
    flex: 1;
  }
  .item {
    display: flex;
    gap: 8px;
    padding: 6px 10px;
    border-bottom: 1px solid var(--border);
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
    width: 15px;
    height: 15px;
  }
  .body {
    min-width: 0;
    flex: 1;
  }
  .text {
    overflow-wrap: anywhere;
  }
  .count {
    margin-left: 6px;
    color: var(--text-muted);
    font-size: var(--size-badge);
  }
  .meta {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    margin-top: 2px;
    font-size: var(--size-list);
    color: var(--text-faint);
  }
  .act {
    padding: 0;
    border: 0;
    background: none;
    color: var(--text-muted);
    cursor: pointer;
    font-size: var(--size-list);
  }
  .act.fix {
    color: var(--link);
  }
  .act:hover {
    text-decoration: underline;
  }
</style>
