<!--
  The content of the tool window `id`, wherever it shows: docked in the project window or in a window of its own.
  The one place that says which component each tool window is.
-->
<script lang="ts">
  import type { Workspace } from "../shell/workspace.svelte";
  import EntitiesTool from "./EntitiesTool.svelte";
  import LanguageTool from "./LanguageTool.svelte";
  import type { ToolId, ToolLayout } from "./layout.svelte";
  import NotificationsTool from "./NotificationsTool.svelte";
  import ProblemsTool from "./ProblemsTool.svelte";
  import ProjectTool from "./ProjectTool.svelte";

  let {
    ws,
    layout,
    id,
    locate = null,
    onlocated,
    locateEntity = null,
    onlocatedEntity,
  }: {
    ws: Workspace;
    layout: ToolLayout;
    id: ToolId;
    /** The document or file the Project tool window selects. */
    locate?: { doc: number } | { path: string } | null;
    onlocated?: () => void;
    /** The entity the Entities tool window selects. */
    locateEntity?: { iri: string } | null;
    onlocatedEntity?: () => void;
  } = $props();
</script>

{#if id === "entities"}
  <EntitiesTool {ws} {layout} locate={locateEntity} onlocated={onlocatedEntity} />
{:else if id === "project"}
  <ProjectTool {ws} {layout} {locate} {onlocated} />
{:else if id === "notifications"}
  <NotificationsTool {ws} {layout} />
{:else if id === "problems"}
  <ProblemsTool {ws} {layout} />
{:else if id === "language"}
  <LanguageTool {ws} {layout} />
{:else}
  <!-- The Entities tool windows of one kind (Classes, Object Properties …): a new kind is a new tree. -->
  {#key id}<EntitiesTool {ws} {layout} {id} />{/key}
{/if}
