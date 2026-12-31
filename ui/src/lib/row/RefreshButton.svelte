<!-- Fetches a web import anew. Its two arrows turn while the import is fetched, wherever that was asked for. -->
<script lang="ts">
  import { icons } from "../icons";
  import { t } from "../i18n/i18n.svelte";
  import { motion } from "../shell/tabbar";

  let { name, fetching, onrefresh }: { /** What is fetched, for assistive technology. */ name: string; fetching: boolean; onrefresh: () => void } = $props();
</script>

<button
  type="button"
  class="ib sm refresh"
  class:turning={fetching}
  class:still={motion() === 0}
  disabled={fetching}
  title={t("refresh-web")}
  aria-label={t("refresh-something", { name })}
  onclick={(event) => {
    // The row beneath is not pressed.
    event.stopPropagation();
    onrefresh();
  }}>{@html icons.refresh}</button
>

<style>
  .refresh.turning :global(svg) {
    animation: turn 0.9s linear infinite;
  }
  .refresh.turning.still :global(svg) {
    animation: none;
    opacity: 0.5;
  }
  .refresh:disabled {
    cursor: default;
  }
  @keyframes turn {
    to {
      transform: rotate(360deg);
    }
  }
</style>
