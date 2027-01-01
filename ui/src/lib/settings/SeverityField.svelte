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

  /** How long after a letter the next one still belongs to its word, in milliseconds. */
  const TYPING = 1000;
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
  /** The letters typed one soon after the other, and when the last one was. */
  let typed = "";
  let typedAt = 0;
  const at = $derived(choices.findIndex((choice) => choice.value === value));

  $effect(() => {
    if (disabled) open = false;
  });
  // Set from elsewhere: what is marked would undo it.
  $effect(() => {
    void at;
    open = false;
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

  /** Whether `event` types a letter of a word: a space only within one, as alone it opens the list. */
  function typing(event: KeyboardEvent): boolean {
    if (event.key.length !== 1 || event.ctrlKey || event.metaKey || event.altKey) return false;
    return event.key !== " " || (typed !== "" && event.timeStamp - typedAt < TYPING);
  }

  /** The entry that begins with what is typed, from the entry `from` on and round at the end: a letter alone, also one
   *  typed again and again, goes on to the next one; `null` if none does. */
  function finds(event: KeyboardEvent, from: number): number | null {
    typed = (event.timeStamp - typedAt < TYPING ? typed : "") + event.key.toLowerCase();
    typedAt = event.timeStamp;
    const again = [...typed].every((letter) => letter === typed[0]);
    const sought = again ? typed[0] : typed;
    const begins = choices.map((_, step) => (from + (again ? 1 : 0) + step) % choices.length).find((index) => choices[index].text.toLowerCase().startsWith(sought));
    return begins ?? null;
  }

  /** Where `event` goes from the entry `from`; `null` if nowhere. */
  function goes(event: KeyboardEvent, from: number): number | null {
    if (event.ctrlKey || event.metaKey || event.altKey) return null;
    if (event.key === "ArrowDown") return Math.min(from + 1, choices.length - 1);
    if (event.key === "ArrowUp") return Math.max(from - 1, 0);
    if (event.key === "Home") return 0;
    if (event.key === "End") return choices.length - 1;
    return null;
  }

  function onkeydown(event: KeyboardEvent) {
    if (composing(event)) return;
    const opens = event.key === "F4" || (event.altKey && (event.key === "ArrowDown" || event.key === "ArrowUp"));
    if (open && tabKey(event) && !event.ctrlKey && !event.metaKey && !event.altKey) return take(marked);
    const types = typing(event);
    // Shift alone is part of a capital letter.
    if (!types && event.key !== "Shift") typed = "";
    if (!types && (plainEnter(event) || event.key === " ")) {
      if (open) take(marked);
      else show();
    } else if (opens) {
      if (open) open = false;
      else show();
    } else {
      const from = open ? marked : at;
      const to = types ? finds(event, from) : goes(event, from);
      if (to === null && !types) return;
      // A space typed that finds nothing would still press the field.
      if (to !== null && open) marked = to;
      else if (to !== null) take(to);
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
  <AnchoredPopup anchor={field} {label} role="group" width={{ min: field.getBoundingClientRect().width, max: 520 }} focus={false} onclose={shut}>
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
