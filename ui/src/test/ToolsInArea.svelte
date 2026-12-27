<!-- The tool windows of a layout in their area, as the app puts them there, each empty: for tests of what they do as they come and go. -->
<script lang="ts">
  import ToolArea from "../lib/tools/ToolArea.svelte";
  import ToolWindow from "../lib/tools/ToolWindow.svelte";
  import type { ToolLayout } from "../lib/tools/layout.svelte";

  let { layout }: { layout: ToolLayout } = $props();
</script>

<ToolArea {layout}>
  {#snippet editor()}<main></main>{/snippet}
  {#snippet tool(id)}<ToolWindow {id} title={id} {layout}><span></span></ToolWindow>{/snippet}
</ToolArea>
