<!-- Per-tab editor/source selection, also used by the focus bar. -->
<script lang="ts">
  import { icons } from "../icons";
  import SegmentToggle from "./SegmentToggle.svelte";
  import type { Tab } from "./workspace.svelte";

  let { tab }: { tab: Tab } = $props();
</script>

<SegmentToggle
  label="View"
  value={tab.mode === "source" ? "source" : "editor"}
  options={[
    { value: "editor", icon: icons.rows, label: "Editor", title: "Editor (Ctrl+Alt+E)" },
    { value: "source", icon: icons.code, label: "Source Text", title: "Source Text (Ctrl+Alt+E)" },
  ]}
  onchange={(mode) => (tab.mode = mode)}
/>
