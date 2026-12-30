<!-- The light bulb of a selected row, for the pointer: the keys show the same fixes with Show Quick Fixes. -->
<script lang="ts">
  import { quickFixes } from "../actions/edit";
  import { actionTip } from "../actions/menus";
  import { bulbClass, bulbSign } from "./bulb";

  let { error, onopen }: { error: boolean; onopen: (element: HTMLElement) => void } = $props();
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<span
  class={bulbClass(error)}
  role="presentation"
  title={actionTip(quickFixes)}
  onclick={(event) => {
    event.stopPropagation();
    onopen(event.currentTarget);
  }}
  ondblclick={(event) => event.stopPropagation()}>{@html bulbSign(error)}</span
>
