<!-- Per-tab editor/source selection, also used by the focus bar. -->
<script lang="ts">
  import { actionTip } from "../actions/menus";
  import { toggleSource } from "../actions/tab";
  import { icons } from "../icons";
  import SegmentToggle from "./SegmentToggle.svelte";
  import type { Tab } from "./workspace.svelte";

  let { tab }: { tab: Tab } = $props();
</script>

<SegmentToggle
  label="View"
  value={tab.mode === "source" ? "source" : "editor"}
  options={[
    { value: "editor", icon: icons.rows, label: "Editor", title: actionTip(toggleSource, "Editor") },
    { value: "source", icon: icons.code, label: "Source Text", title: actionTip(toggleSource, "Source Text") },
  ]}
  onchange={(mode) => (tab.mode = mode)}
/>
