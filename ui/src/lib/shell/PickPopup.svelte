<!-- Filterable ontology picker with keyboard selection, preview status and extra actions. -->
<script lang="ts">
  import { icons } from "../icons";
  import AnchoredPopup from "../popup/AnchoredPopup.svelte";
  import { overlayScroll } from "../scroll/overlay";
  import { composing, plainEnter } from "./keys";
  import type { MenuEntry } from "./menu";
  import { t } from "../i18n/i18n.svelte";
  import Hit from "../tools/Hit.svelte";
  import { foundIn } from "../tools/hit";

  /** An entry: an ontology with its color class. `pending` while what it would do is not known yet; `blocked` says
   *  why it cannot be picked; `sign` marks it (an import would be needed); `note` is muted text at the right. */
  export interface PickItem {
    id: number;
    name: string;
    tag: string;
    pending?: boolean;
    blocked?: string;
    sign?: string;
    note?: string;
    on?: boolean;
  }

  let {
    heading,
    targets,
    extra,
    anchor,
    onpick,
    onclose,
  }: {
    heading: string;
    targets: PickItem[];
    extra: MenuEntry[];
    anchor: HTMLElement;
    onpick: (target: PickItem) => void;
    onclose: () => void;
  } = $props();

  let filter = $state("");
  let active = $state(0);
  let list: HTMLDivElement | undefined = $state();

  const shown = $derived(targets.filter((t) => foundIn([t.name], filter)));
  const usable = $derived(shown.filter((t) => t.blocked === undefined));

  $effect(() => {
    // The chosen (else the first usable) entry is active while the filter changes.
    void filter;
    active = Math.max(
      0,
      usable.findIndex((t) => t.on),
    );
  });

  function pick(target: PickItem | undefined) {
    if (!target || target.blocked !== undefined) return;
    // First the pick, then the close: the caller still knows what the popup was opened for.
    onpick(target);
    onclose();
  }

  /** The keys of the filter: arrows move the marked entry, Enter picks it. A focused button acts on its own (Enter
   *  clicks it), and a key that ends an input method's composition is the composition's, not the filter's. */
  function onkeydown(event: KeyboardEvent) {
    if (composing(event)) return;
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      if (usable.length === 0) return;
      active = (active + (event.key === "ArrowDown" ? 1 : -1) + usable.length) % usable.length;
      list?.querySelector<HTMLElement>(`[data-id="${usable[active].id}"]`)?.scrollIntoView({ block: "nearest" });
    } else if (plainEnter(event)) pick(usable[active]);
    else return;
    event.preventDefault();
  }
</script>

<AnchoredPopup {anchor} label={heading} {heading} width={{ min: 240, max: 520 }} height={320} {onclose}>
  <div class="pick">
    <input class="in" {onkeydown} bind:value={filter} placeholder={t("filter-ontologies")} aria-label={t("filter-ontologies")} spellcheck="false" />
    <div class="list" role="listbox" aria-label={t("ontology-target")} use:overlayScroll bind:this={list}>
      {#each shown as target (target.id)}
        <button
          type="button"
          class="mopt"
          role="option"
          data-id={target.id}
          aria-selected={target.on ?? usable[active]?.id === target.id}
          class:on={usable[active]?.id === target.id}
          class:chosen={target.on}
          disabled={target.blocked !== undefined}
          title={target.blocked ?? target.sign}
          onclick={() => pick(target)}
          ><span class="od {target.tag}"></span><span class="name"><Hit text={target.name} query={filter} /></span>{#if target.note}<span class="note">{target.note}</span>{/if}{#if target.sign}<span
              class="imp"
              role="img"
              aria-label={target.sign}>{@html icons.arrowSquareIn}</span
            >{:else if target.pending}<span class="wait">…</span>{/if}</button
        >
      {:else}
        <div class="none">{targets.length === 0 ? t("pick-no-other") : t("pick-no-match")}</div>
      {/each}
    </div>
    {#if extra.length > 0}
      <div class="sep"></div>
      {#each extra as entry, i (i)}
        {#if entry.kind === "item"}
          <button
            type="button"
            class="mopt plain"
            disabled={entry.disabled}
            title={entry.title}
            onclick={() => {
              onclose();
              entry.run();
            }}>{entry.label}</button
          >
        {:else if entry.kind === "separator"}<div class="sep"></div>{/if}
      {/each}
    {/if}
  </div>
</AnchoredPopup>

<style>
  .pick {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-height: 0;
    padding: 2px;
  }
  .in {
    flex: none;
  }
  .list {
    position: relative;
    overflow-y: auto;
    overscroll-behavior: none;
    min-height: 0;
  }
  .mopt {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    height: 26px;
    padding: 0 8px;
    border: 0;
    background: none;
    border-radius: var(--radius-control);
    cursor: pointer;
    font-size: var(--size-list);
    text-align: left;
    color: var(--text);
    flex: none;
    white-space: nowrap;
  }
  .mopt:hover:not(:disabled) {
    background: var(--hover-tint);
  }
  .mopt.on {
    background: var(--bg-select);
  }
  .mopt.chosen .name {
    font-weight: 600;
  }
  .note {
    margin-left: auto;
    padding-left: 12px;
    color: var(--text-faint);
    font-size: var(--size-small);
  }
  .mopt:disabled {
    color: var(--text-dim);
    cursor: default;
  }
  .mopt.plain {
    font-family: var(--font-ui);
  }
  /* The full name: the popup grows with it. */
  .name {
    flex: 1 0 auto;
    font-family: var(--font-mono);
  }
  .imp,
  .wait {
    margin-left: auto;
    padding-left: 12px;
    display: inline-flex;
    color: var(--text-muted);
  }
  .imp :global(svg) {
    width: 14px;
    height: 14px;
  }
  .none {
    padding: 4px 8px;
    font-size: var(--size-list);
    color: var(--text-faint);
  }
  .sep {
    height: 1px;
    margin: 2px 4px;
    background: var(--border-popup);
    flex: none;
  }
</style>
