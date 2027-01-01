<!-- The view of a tab: editor or source, or of a Markdown file source, both or rendered. Also in the focus bar. -->
<script lang="ts">
  import { actionTip } from "../actions/menus";
  import { toggleSource } from "../actions/tab";
  import { icons } from "../icons";
  import SegmentToggle from "./SegmentToggle.svelte";
  import { showsMarkdown, type Tab, type Workspace } from "./workspace.svelte";
  import { t } from "../i18n/i18n.svelte";

  let { ws, tab }: { ws: Workspace; tab: Tab } = $props();
</script>

{#if showsMarkdown(tab.target)}
  <SegmentToggle
    label={t("view-toggle")}
    value={tab.fileView}
    options={[
      { value: "source", icon: icons.code, label: t("view-source"), title: actionTip(toggleSource, t("view-source")) },
      { value: "both", icon: icons.columns, label: t("view-both"), title: t("view-both") },
      { value: "rendered", icon: icons.eye, label: t("view-rendered"), title: actionTip(toggleSource, t("view-rendered")) },
    ]}
    onchange={(view) => ws.setFileView(tab, view)}
  />
{:else}
  <SegmentToggle
    label={t("view-toggle")}
    value={tab.mode === "source" ? "source" : "editor"}
    options={[
      { value: "editor", icon: icons.rows, label: t("menu-editor"), title: actionTip(toggleSource, t("menu-editor")) },
      { value: "source", icon: icons.code, label: t("view-source"), title: actionTip(toggleSource, t("view-source")) },
    ]}
    onchange={(mode) => ws.setMode(tab, mode)}
  />
{/if}
