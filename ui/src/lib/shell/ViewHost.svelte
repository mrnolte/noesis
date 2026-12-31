<!--
  What every window with views has, the project window as the editor and tool windows: the popups of the rows with
  their context (current ontology, revision), the dialogs the views ask for, messages, drops and the keys of the views.
  A window wraps its content in it, so the context is there before the first view.
-->
<script lang="ts">
  import type { Snippet } from "svelte";
  import { onMount } from "svelte";
  import DragLayer from "../drag/DragLayer.svelte";
  import ContextPopup from "../popup/ContextPopup.svelte";
  import { setPopupFrom } from "../popup/answers";
  import { Hover } from "../popup/hover.svelte";
  import { followLink, linkTarget, openFile, openTarget } from "../popup/links";
  import { setPopupContext } from "../popup/side.svelte";
  import Balloons from "./Balloons.svelte";
  import FileDrop from "./FileDrop.svelte";
  import type { FileDrops } from "./filedrops.svelte";
  import MissingDeclarationsDialog from "./MissingDeclarations.svelte";
  import ActionDialog from "./ActionDialog.svelte";
  import SaveDialogs from "./SaveDialogs.svelte";
  import SettingsDialog from "../settings/SettingsDialog.svelte";
  import type { ProjectWindow } from "../actions/context";
  import { windowKeydown } from "../actions/registry";
  import type { Workspace } from "./workspace.svelte";

  let {
    ws,
    drops = null,
    projectWindow = null,
    tabs = true,
    onmore,
    children,
  }: {
    ws: Workspace;
    /** Files from the Explorer, where the window takes them. */
    drops?: FileDrops | null;
    /** The project window's own: its tool windows, its project and its dialogs. */
    projectWindow?: ProjectWindow | null;
    /** Whether the window has tabs of its own; a tool window only mirrors those of its project window. */
    tabs?: boolean;
    /** „More“ of a message: the Notifications tool window, where the window has it. */
    onmore?: () => void;
    children: Snippet;
  } = $props();

  // A window has one workspace for its life.
  // svelte-ignore state_referenced_locally
  const workspace = ws;
  const hover = new Hover(
    (target) => openTarget(workspace, target),
    (href) => void followLink(workspace, href),
    (path) => openFile(workspace, path),
    (href) => linkTarget(workspace, href),
  );
  setPopupFrom(() => workspace.current);
  setPopupContext({
    revision: () => workspace.revision,
    tagClass: (doc) => workspace.tagClass(doc),
    showAt: (element, target) => hover.showAt(element, target),
    pin: (element, ids, position, origin) => hover.pinElement(element, ids, position, origin),
  });

  onMount(() => hover.attach(document));

  const onkeydown = (event: KeyboardEvent) => windowKeydown(event, ws, tabs, projectWindow);
</script>

<svelte:window {onkeydown} />

{@render children()}
<Balloons notifications={ws.notifications} {onmore} />
<DragLayer />
<ContextPopup {hover} {ws} revision={ws.revision} tagClass={(doc) => ws.tagClass(doc)} onerror={(error) => ws.report(error)} />
<SaveDialogs {ws} />
<MissingDeclarationsDialog declarations={ws.declarations} />
{#if ws.settingsOpen}<SettingsDialog {ws} onclose={() => (ws.settingsOpen = false)} />{/if}
{#if drops && ws.project !== null}<FileDrop {drops} />{/if}
{#if ws.dialog.current}
  {@const request = ws.dialog.current}
  {#key request}
    <ActionDialog {ws} {request} />
  {/key}
{/if}
