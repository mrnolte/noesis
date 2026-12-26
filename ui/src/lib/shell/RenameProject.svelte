<!--
  Edits the project display name. Enter submits a changed name; Escape or the backdrop
  cancels. An empty name restores the folder name.
-->
<script lang="ts">
  import { onMount } from "svelte";
  import Dialog from "./Dialog.svelte";
  import { DialogAction } from "./dialogs.svelte";
  import { around, GAP, t } from "../i18n/i18n.svelte";

  let {
    name,
    folder,
    onrename,
    onclose,
  }: {
    /** The project's display name now. */
    name: string;
    /** The folder's name: the name without one of its own. */
    folder: string;
    /** Enter: the new name, maybe empty. */
    onrename: (name: string) => void | Promise<boolean>;
    onclose: () => void;
  } = $props();

  // The name it starts with; the field is the user's from then on.
  // svelte-ignore state_referenced_locally
  let text = $state(name);
  let input: HTMLInputElement | undefined = $state();
  const action = new DialogAction();

  onMount(() => {
    input?.focus();
    input?.select();
  });

  function submit() {
    const value = text;
    if (value.trim() === name) {
      onclose();
      return;
    }
    void action.run(async () => {
      const renamed = onrename(value);
      if (renamed === undefined || await renamed) onclose();
    }, () => {});
  }
</script>

<Dialog title={t("rename-project")} compact busy={action.busy} onsubmit={submit} {onclose}>
  <div class="h">{t("rename-project")}</div>
  <input
    class="field"
    aria-label={t("rename-project-name")}
    placeholder={folder}
    spellcheck="false"
    bind:this={input}
    bind:value={text}
  />
  {@const [before, after] = around("rename-saved", { file: GAP })}
  <div class="hint">{before}<code>.noesis/settings.toml</code>{after}</div>
</Dialog>

<style>
  .h {
    padding: 12px 18px 0;
    font-size: var(--size-small);
    font-weight: 600;
    color: var(--text-muted);
  }
  .field {
    display: block;
    width: 100%;
    padding: 8px 18px 12px;
    border: 0;
    border-bottom: 1px solid var(--separator);
    background: transparent;
    color: var(--text-strong);
    font: inherit;
    font-size: var(--size-title);
    outline: none;
  }
  .field::placeholder {
    color: var(--text-faint);
  }
  .hint {
    padding: 8px 18px 12px;
    font-size: var(--size-small);
    color: var(--text-faint);
  }
  .hint code {
    font-family: var(--font-mono);
  }
</style>
