<!-- Where an option is set: for the user or in the project. -->
<script lang="ts">
  import type { Message } from "../api/bindings";
  import { t, worded } from "../i18n/i18n.svelte";
  import type { EditedLayer, SettingsDraft } from "./draft.svelte";

  let {
    draft,
    title,
    layer,
    edited,
    onchoose,
  }: {
    draft: SettingsDraft;
    /** The title of the option. */
    title: Message;
    /** The layer shown. */
    layer: EditedLayer;
    /** Whether something is changed on a layer: it can be reached though nothing can be set on it. */
    edited: (layer: EditedLayer) => boolean;
    onchoose: (layer: EditedLayer) => void;
  } = $props();

  const choices = $derived<[EditedLayer, string, string][]>([
    ["User", t("settings-for-me"), t("settings-for-me-tip")],
    ["Project", t("settings-for-project"), t("settings-for-project-tip")],
  ]);
</script>

<span class="layers" role="group" aria-label={t("settings-layer", { option: title })}>
  {#each choices as [of, name, tip] (of)}
    {@const why = draft.locked(of)}
    <button type="button" class:on={layer === of} aria-pressed={layer === of} disabled={why !== null && layer !== of && !edited(of)} title={why ? worded(why) : tip} onclick={() => onchoose(of)}>{name}</button>
  {/each}
</span>

<style>
  .layers {
    flex: none;
    display: inline-flex;
    border: 1px solid var(--border-field);
    border-radius: var(--radius-control);
    overflow: hidden;
  }
  button {
    height: 22px;
    padding: 0 8px;
    border: 0;
    background: none;
    color: var(--text-muted);
    font: inherit;
    font-size: var(--size-small);
    cursor: pointer;
  }
  button + button {
    border-left: 1px solid var(--border-field);
  }
  button:hover:not(:disabled) {
    background: var(--hover-tint);
  }
  button.on {
    background: var(--bg-select);
    color: var(--text);
  }
  button:disabled {
    opacity: 0.5;
    cursor: default;
  }
  button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
</style>
