<!-- Description logic typography shared by metrics and Language: script letters, raised + and (D), with an accessible plain name. -->
<script lang="ts">
  import { dlName } from "./dlname";

  let { name, size = 14 }: { name: string; size?: number } = $props();
</script>

<span class="dln" style:font-size="{size}px" role="img" aria-label={name}
  >{#each dlName(name) as part, i (i)}{#if part.raised}<sup>{part.text}</sup>{:else}{part.text}{/if}{/each}</span
>

<style>
  .dln {
    font-family: "Cambria Math", "STIX Two Math", "Latin Modern Math", "Noto Sans Math", serif;
    font-style: normal;
    font-weight: 400;
    letter-spacing: 0.02em;
    white-space: nowrap;
  }
  .dln sup {
    font-size: 0.7em;
    line-height: 0;
  }
</style>
