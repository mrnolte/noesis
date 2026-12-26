<!-- Read-only provenance marker. Web ontologies offer Create Local Copy and Edit through a quick-fix menu. -->
<script lang="ts">
  import { commands } from "../api/bindings";
  import { call } from "../api/core";
  import ContextMenu, { menuAt, type OpenMenu } from "../shell/ContextMenu.svelte";
  import { tab } from "../view/context";
  import Lock from "./icons/Lock.svelte";
  import { t } from "../i18n/i18n.svelte";

  let { doc, title, small = false }: { doc: number; title?: string; small?: boolean } = $props();
  /** Why it is locked. */
  const why = $derived(title ?? t("read-only"));
  const ctx = tab();

  const online = $derived(ctx.ws.infos().some((d) => d.id === doc && d.origin.type === "Web"));
  let menu: OpenMenu | null = $state(null);

  function open(event: MouseEvent) {
    menu = {
      entries: [
        { kind: "heading", label: t("quick-fix") },
        {
          kind: "item",
          label: t("lock-local-copy"),
          title: t("lock-local-copy-tip"),
          run: () => void call(commands.makeLocalCopy(doc)).catch((err) => ctx.ws.report(err)),
        },
      ],
      ...menuAt({ x: event.clientX, y: event.clientY }, event.currentTarget as HTMLElement),
      label: t("lock-ontology"),
    };
  }
</script>

{#if online}
  <button type="button" class="lock fix" class:small title={t("lock-click", { why })} aria-label={t("lock-read-only-fix")} aria-haspopup="menu" onclick={open}><Lock /></button>
  {#if menu}<ContextMenu {menu} onclose={() => (menu = null)} />{/if}
{:else}
  <span class="lock" class:small title={why} role="img" aria-label={t("read-only")}><Lock /></span>
{/if}

<style>
  .lock {
    width: 22px;
    height: 22px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-faint);
  }
  .lock :global(svg) {
    width: 12px;
    height: 12px;
  }
  .lock.small {
    width: 14px;
    height: 14px;
    margin-right: -3px;
  }
  .lock.small :global(svg) {
    width: 10px;
    height: 10px;
  }
  .fix {
    padding: 0;
    border: 0;
    border-radius: var(--radius-pill);
    background: none;
    cursor: pointer;
  }
  .fix:hover {
    color: var(--text);
    background: var(--hover-tint);
  }
</style>
