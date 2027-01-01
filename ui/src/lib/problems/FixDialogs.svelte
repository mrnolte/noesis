<!--
  Quick-fix preview and input dialogs. Apply accepts the change shown; the fix sends its key, and the core refuses
  to apply another change.
-->
<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { commands, type Message } from "../api/bindings";
  import { call, messageOf } from "../api/core";
  import { t, worded } from "../i18n/i18n.svelte";
  import Dialog from "../shell/Dialog.svelte";
  import { DialogAction, type QuickfixRequest } from "../shell/dialogs.svelte";
  import { openDialogWords } from "../shell/opendialog";
  import { openFile } from "../popup/links";
  import type { Workspace } from "../shell/workspace.svelte";
  import ChangeShown from "./ChangeShown.svelte";

  let { ws, request, onclose }: { ws: Workspace; request: QuickfixRequest; onclose: () => void } = $props();
  const session = untrack(() => ws.session);
  const action = new DialogAction();
  const dialog = $derived(request.value);
  let text = $state(untrack(() => request.type === "quickfixInput" ? request.value.initial : ""));
  let field: HTMLInputElement | undefined = $state();
  /** Why the fix did not take the text; gone with the next change of it. */
  let refused = $state<{ text: string; why: Message } | null>(null);
  const why = $derived(refused?.text === text.trim() ? refused.why : null);

  onMount(() => field?.focus());

  const preview = $derived(dialog.type === "preview" ? dialog.preview : null);
  const current = () => session.alive && ws.dialog.current === request;

  function report(error: unknown) {
    if (current()) ws.report(error);
  }

  function apply() {
    const asked = dialog;
    if (asked.type !== "preview" || !current()) return;
    void action.run(async () => asked.resolve(true), report);
  }

  async function browse() {
    if (dialog.type !== "input" || !current()) return;
    try {
      const chosen = await call(commands.chooseFile(openDialogWords(worded(dialog.prompt))));
      if (chosen !== null && current()) text = chosen;
    } catch (error) {
      report(error);
    }
  }

  function submit() {
    const value = text.trim();
    const asked = dialog;
    if (asked.type !== "input" || value === "" || !current()) return;
    refused = null;
    void action.run(() => asked.resolve(value), (error) => {
      refused = { text: value, why: messageOf(error) };
      field?.focus();
    });
  }
</script>

{#if dialog.type === "preview" && preview}
  <Dialog onsubmit={apply} busy={action.busy} title={worded(dialog.title)} {onclose}>
    <div class="qp">
      {#if dialog.changed}<div class="note">{t("fix-preview-changed")}</div>{/if}
      <ChangeShown {preview} />
      {#if preview.files.length > 0}
        <div class="files">
          {#each preview.files as file (file)}
            <button type="button" class="file" onclick={() => openFile(ws, file)}>{file}</button>
          {/each}
        </div>
      {/if}
    </div>
    {#snippet footer()}
      <button type="button" class="btn" onclick={onclose}>{t("button-cancel")}</button>
      <button type="button" class="btn pri" disabled={action.busy} onclick={apply}>{t("button-apply")}</button>
    {/snippet}
  </Dialog>
{:else if dialog.type === "input"}
  <Dialog onsubmit={submit} busy={action.busy} submitReady={text.trim() !== ""} title={worded(dialog.title)} {onclose}>
    <div class="qi">
      <label for="fix-input">{worded(dialog.prompt)}</label>
      <div class="row">
        <input id="fix-input" class="in lg" type="text" bind:this={field} bind:value={text} spellcheck="false" aria-invalid={why !== null} aria-describedby={why === null ? undefined : "fix-refused"} />
        {#if dialog.kind === "FilePath"}<button type="button" class="btn" onclick={() => void browse()}>{t("button-browse")}</button>{/if}
      </div>
      {#if why !== null}<div class="refused" id="fix-refused" role="alert">{worded(why)}</div>{/if}
    </div>
    {#snippet footer()}
      <button type="button" class="btn" onclick={onclose}>{t("button-cancel")}</button>
      <button type="button" class="btn pri" disabled={action.busy || text.trim() === ""} onclick={submit}>{t("button-ok")}</button>
    {/snippet}
  </Dialog>
{/if}

<style>
  .qp {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 360px;
    max-width: 640px;
    font-size: var(--size-mono);
  }
  .note {
    color: var(--text-muted);
  }
  .files {
    display: flex;
    flex-direction: column;
    gap: 2px;
    margin-top: 6px;
  }
  .file {
    align-self: flex-start;
    min-height: 24px;
    padding: 0;
    border: 0;
    background: none;
    font: inherit;
    font-family: var(--font-mono);
    font-size: var(--size-small);
    color: var(--link);
    cursor: pointer;
    text-align: left;
    overflow-wrap: anywhere;
  }
  .file:hover {
    text-decoration: underline;
  }
  .qi {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 420px;
  }
  .qi .row {
    display: flex;
    gap: 6px;
  }
  .refused {
    max-width: 640px;
    font-size: var(--size-small);
    color: var(--error-text);
    overflow-wrap: anywhere;
  }
  .qi .in {
    flex: 1;
    min-width: 0;
    font-family: var(--font-mono);
  }
</style>
