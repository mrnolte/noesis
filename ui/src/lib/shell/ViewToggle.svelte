<!-- Per-tab editor/source selection, also used by the focus bar. -->
<script lang="ts">
  import { actionTip } from "../actions/menus";
  import { toggleSource } from "../actions/tab";
  import { icons } from "../icons";
  import SegmentToggle from "./SegmentToggle.svelte";
  import type { Tab } from "./workspace.svelte";
  import { t } from "../i18n/i18n.svelte";

  let { tab }: { tab: Tab } = $props();
</script>

<SegmentToggle
  label={t("view-toggle")}
  value={tab.mode === "source" ? "source" : "editor"}
  options={[
    { value: "editor", icon: icons.rows, label: t("menu-editor"), title: actionTip(toggleSource, t("menu-editor")) },
    { value: "source", icon: icons.code, label: t("view-source"), title: actionTip(toggleSource, t("view-source")) },
  ]}
  onchange={(mode) => (tab.mode = mode)}
/>
