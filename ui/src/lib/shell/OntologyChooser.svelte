<!--
  Edits a multi-ontology filter beside its originating menu. Toggling keeps the chooser open;
  Escape or a pointer press outside both menu and chooser closes it.
-->
<script lang="ts">
  import { untrack } from "svelte";
  import AnchoredPopup from "../popup/AnchoredPopup.svelte";
  import { shownChosen, toggled } from "./scope";
  import type { Workspace } from "./workspace.svelte";

  import type { Chooser } from "./dialogs.svelte";
  import { t } from "../i18n/i18n.svelte";

  let { ws, chooser, onclose }: { ws: Workspace; chooser: Chooser; onclose: () => void } = $props();

  // Beside the menu it was opened from, its top at the entry; where it opens is read once.
  const anchor = untrack(() => {
    const top = chooser.y - 14;
    const menu = chooser.menu ?? { left: chooser.x, right: chooser.x };
    return { left: menu.left, right: menu.right, top, bottom: top };
  });

  const chosen = $derived(new Set(shownChosen(chooser.get())));
</script>

<AnchoredPopup {anchor} label={chooser.title} heading={chooser.title} role="group" side="beside" layer="menu" width={{ min: 240, max: 560 }} outside=".menu-pop" {onclose}>
  {#each ws.infos() as info (info.id)}
    {@const on = chosen.has(info.id)}
    <button
      type="button"
      class="mi"
      role="menuitemcheckbox"
      aria-checked={on}
      title={info.path.path}
      onclick={() => chooser.set(toggled(chooser.get(), info.id))}
    >
      <span class="chk">{on ? "✓" : ""}</span>
      <span class="lab">{ws.ontologyName(info.id)}</span>
    </button>
  {:else}
    <div class="pop-head">{t("pick-none")}</div>
  {/each}
</AnchoredPopup>

<style>
  .lab {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
