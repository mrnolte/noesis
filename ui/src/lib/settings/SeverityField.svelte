<!--
  The severity a rule is set to, with the sign its problems have: in the field and before each entry of its list, which
  no `select` can show on every system. It takes the keys of one: shut, they set the value at once, open, they move the
  mark, and Enter, Space and Tab take what is marked. The focus stays on the field.
-->
<script lang="ts" module>
  import type { Choice, UNSET } from "./rules";

  /** An entry of the list: `shows` is the severity whose sign it has. */
  export interface SeverityChoice {
    value: Choice | typeof UNSET;
    shows: Choice;
    text: string;
  }
</script>

<script lang="ts">
  import { icons } from "../icons";
  import AnchoredPopup from "../popup/AnchoredPopup.svelte";
  import { cutTip } from "../popup/cutTip";
  import { composing, plainEnter, tabKey } from "../shell/keys";
  import { iconOf } from "./rules";

  let {
    id,
    label,
    choices,
    value,
    disabled,
    title,
    describedby,
    onchange,
  }: {
    /** The id of the field, for its `label` element. */
    id: string;
    /** The name of the list. */
    label: string;
    choices: SeverityChoice[];
    value: SeverityChoice["value"];
    disabled: boolean;
    title?: string;
    describedby: string;
    onchange: (to: SeverityChoice["value"]) => void;
  } = $props();

  let field: HTMLButtonElement | undefined = $state();
  let list: HTMLElement | undefined = $state();
  let open = $state(false);
  /** The entry the keys are at in the open list. */
  let marked = $state(0);
  const at = $derived(choices.findIndex((choice) => choice.value === value));

  $effect(() => {
    if (disabled) open = false;
  });
  $effect(() => {
    list?.children[marked]?.scrollIntoView({ block: "nearest" });
  });

  function show() {
    // WebKit gives a pressed button no focus; without it the keys would go to what is behind the list.
    field?.focus({ preventScroll: true });
    marked = Math.max(0, at);
    open = true;
  }

  function shut() {
    open = false;
    field?.focus();
  }

  function take(index: number) {
    open = false;
    if (index !== at) onchange(choices[index].value);
  }

  /** Where `event` goes from the entry `from`: the next one a letter begins, round at the end; `null` if nowhere. */
  function goes(event: KeyboardEvent, from: number): number | null {
    if (event.ctrlKey || event.metaKey || event.altKey) return null;
    if (event.key === "ArrowDown") return Math.min(from + 1, choices.length - 1);
    if (event.key === "ArrowUp") return Math.max(from - 1, 0);
    if (event.key === "Home") return 0;
    if (event.key === "End") return choices.length - 1;
    const letter = event.key.toLowerCase();
    const begins = choices.map((_, step) => (from + 1 + step) % choices.length).find((index) => choices[index].text.toLowerCase().startsWith(letter));
    return begins ?? null;
  }

  function onkeydown(event: KeyboardEvent) {
    if (composing(event)) return;
    const opens = event.key === "F4" || (event.altKey && (event.key === "ArrowDown" || event.key === "ArrowUp"));
    if (open && tabKey(event)) return take(marked);
    if (plainEnter(event) || event.key === " ") {
      if (open) take(marked);
      else show();
    } else if (opens) {
      if (open) open = false;
      else show();
    } else {
      const to = goes(event, open ? marked : at);
      if (to === null) return;
      if (open) marked = to;
      else take(to);
    }
    event.preventDefault();
  }
</script>

<button
  type="button"
  class="in field"
  role="combobox"
  {id}
  {value}
  {disabled}
  {title}
  aria-haspopup="listbox"
  aria-expanded={open}
  aria-controls={open ? `${id}-list` : undefined}
  aria-activedescendant={open ? `${id}-${marked}` : undefined}
  aria-describedby={describedby}
  bind:this={field}
  onclick={() => (open ? shut() : show())}
  {onkeydown}
>
  {#if choices[at]}{@render entry(choices[at])}{/if}
  <span class="car" aria-hidden="true">{@html icons.caretDown}</span>
</button>

{#snippet entry({ shows, text }: SeverityChoice)}
  <span class="sign s-{shows}" aria-hidden="true">{@html iconOf(shows)}</span><span class="text" use:cutTip={text}>{text}</span>
{/snippet}

{#if open && field}
  <AnchoredPopup anchor={field} {label} role="group" width={{ min: field.offsetWidth, max: 520 }} focus={false} onclose={shut}>
    <!-- A press keeps the focus on the field. -->
    <div role="listbox" id="{id}-list" aria-label={label} tabindex="-1" bind:this={list} onmousedown={(e) => e.preventDefault()}>
      {#each choices as choice, index (choice.value)}
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_interactive_supports_focus (the field has the focus and the keys) -->
        <div
          class="option"
          class:marked={index === marked}
          role="option"
          id="{id}-{index}"
          data-value={choice.value}
          aria-selected={index === at}
          onpointermove={() => (marked = index)}
          onclick={() => take(index)}
        >
          {@render entry(choice)}
        </div>
      {/each}
    </div>
  </AnchoredPopup>
{/if}

<style>
  .field,
  .option {
    display: flex;
    align-items: center;
    gap: 6px;
    text-align: left;
  }
  .field {
    flex: 0 1 210px;
  }
  .field:disabled {
    opacity: 0.7;
  }
  .text {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .option {
    height: 26px;
    padding: 0 8px;
    border-radius: var(--radius-control);
    font-size: var(--size-mono);
    cursor: default;
  }
  .option.marked {
    background: var(--bg-select);
  }
  .sign,
  .car {
    display: inline-flex;
    flex: none;
  }
  .sign :global(svg) {
    width: 13px;
    height: 13px;
  }
  .car :global(svg) {
    width: 10px;
    height: 10px;
  }
  .s-Error {
    color: var(--error);
  }
  .s-Warning {
    color: var(--squiggle-warning);
  }
  .s-WeakWarning {
    color: var(--squiggle-weak);
  }
  .s-Info,
  .s-Off {
    color: var(--text-muted);
  }
</style>
