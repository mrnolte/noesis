<script lang="ts">
  import { untrack } from "svelte";
  import FixDialogs from "../problems/FixDialogs.svelte";
  import DeleteEntities from "./DeleteEntities.svelte";
  import DeleteFiles from "./DeleteFiles.svelte";
  import type { DialogRequest } from "./dialogs.svelte";
  import MoveAxioms from "./MoveAxioms.svelte";
  import NewEntity from "./NewEntity.svelte";
  import NewFile from "./NewFile.svelte";
  import OntologyChooser from "./OntologyChooser.svelte";
  import { projectName } from "./recent";
  import RenameProject from "./RenameProject.svelte";
  import type { Workspace } from "./workspace.svelte";

  let { ws, request: asked }: { ws: Workspace; request: DialogRequest } = $props();

  // A keyed host mounts one instance per request. Late callbacks still belong to that instance.
  const request = untrack(() => asked);
  const owner = untrack(() => ws.dialog);
  const close = () => owner.close(request);
</script>

{#if request.type === "chooseOntologies"}
  <OntologyChooser {ws} chooser={request.value} onclose={close} />
{:else if request.type === "quickfixInput" || request.type === "quickfixPreview"}
  <FixDialogs {ws} {request} onclose={close} />
{:else if ws.project}
  {#if request.type === "newEntity"}
    <NewEntity {ws} context={request.value} onclose={close} />
  {:else if request.type === "newFile"}
    <NewFile {ws} kind={request.value.kind} folder={request.value.folder} onclose={close} />
  {:else if request.type === "deleteFiles"}
    <DeleteFiles {ws} paths={request.value} onclose={close} />
  {:else if request.type === "deleteEntities"}
    <DeleteEntities {ws} iris={request.value.iris} names={request.value.names} onclose={close} />
  {:else if request.type === "moveAxioms"}
    <MoveAxioms {ws} ids={request.value.ids} to={request.value.to} onclose={close} />
  {:else if request.type === "renameProject"}
    <RenameProject name={ws.project.name} folder={projectName(ws.project.root)} onrename={(name) => ws.rename(name)} onclose={close} />
  {/if}
{/if}
