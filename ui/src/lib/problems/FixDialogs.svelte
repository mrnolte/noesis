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
  import Note from "../shell/Note.svelte";
  import { DialogAction, type QuickfixRequest } from "../shell/dialogs.svelte";
  import { openDialogWords } from "../shell/opendialog";
  import Tokens from "../row/Tokens.svelte";
  import { openFile } from "../popup/links";
  import type { Workspace } from "../shell/workspace.svelte";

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
      {#each preview.removed as tokens, i (i)}
        <div class="line rm"><span class="sign">−</span><Tokens {tokens} /></div>
      {/each}
      {#each preview.added as tokens, i (i)}
        <div class="line ad"><span class="sign">+</span><Tokens {tokens} /></div>
      {/each}
      {#if preview.other.length > 0}
        <ul class="other">
          {#each preview.other as line, i (i)}<li>{worded(line)}</li>{/each}
        </ul>
      {/if}
      {#if preview.removed.length === 0 && preview.added.length === 0 && preview.other.length === 0}
        <div class="note">{t("fix-no-axioms")}</div>
      {/if}
      {#each preview.warnings as warning, i (i)}<Note kind="warn"><span>{worded(warning)}</span></Note>{/each}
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
  .line {
    display: flex;
    gap: 8px;
    padding: 2px 8px;
    border-radius: var(--radius-control);
    font-family: var(--font-mono);
  }
  .rm {
    background: var(--bg-removed);
    box-shadow: inset 3px 0 0 var(--diff-removed);
  }
  .ad {
    background: var(--bg-added);
    box-shadow: inset 3px 0 0 var(--diff-added);
  }
  .sign {
    flex: none;
    width: 1ch;
    font-weight: 700;
  }
  .rm .sign {
    color: var(--diff-removed);
  }
  .ad .sign {
    color: var(--diff-added);
  }
  .other {
    margin: 4px 0 0;
    padding-left: 18px;
    color: var(--text-soft);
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
  }
  .qi .in {
    flex: 1;
    min-width: 0;
    font-family: var(--font-mono);
  }
</style>
