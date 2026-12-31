<!-- Annotation value type chooser. Core-supplied languages and datatypes populate the lists; datatype hover/focus opens a side popup. -->
<script lang="ts">
  import type { Message, ValueTypeDto, ValueTypes } from "../api/bindings";
  import { onDestroy, tick } from "svelte";
  import { fly } from "svelte/transition";
  import { Requests } from "../async/requests";
  import AnchoredPopup from "../popup/AnchoredPopup.svelte";
  import { Dwell, moved } from "../popup/side.svelte";
  import SidePopup from "../popup/SidePopup.svelte";
  import { overlayScroll } from "../scroll/overlay";
  import { composing } from "../shell/keys";
  import { arrowFocus } from "../shell/keynav";
  import { motion } from "../shell/tabbar";
  import TagPill from "./TagPill.svelte";
  import { msg, oneOf, t, worded } from "../i18n/i18n.svelte";
  import { languageName } from "../i18n/languageName";

  import type { Mark } from "../problems/anchors";

  let {
    mark,
    value,
    label,
    editable,
    load,
    onchange,
  }: {
    mark?: Mark;
    value: ValueTypeDto;
    label: string;
    editable: boolean;
    load: () => Promise<ValueTypes | null>;
    onchange: (value: ValueTypeDto) => void;
  } = $props();

  type Segment = "Language" | "Datatype" | "Iri" | "Plain";
  const SEGMENTS: [Segment, Message][] = [
    ["Language", msg("language-window")],
    ["Datatype", msg("kind-title", { kind: oneOf("Datatype") })],
    ["Iri", msg("iri")],
    ["Plain", msg("value-type-without")],
  ];
  let open = $state(false);
  let segment: Segment = $state("Plain");
  /** Which way the list wipes in: from the right for a segment further right, else from the left. */
  let direction = $state(1);
  const at = $derived(SEGMENTS.findIndex(([id]) => id === segment));

  function choose(next: Segment) {
    const from = SEGMENTS.findIndex(([id]) => id === segment);
    const to = SEGMENTS.findIndex(([id]) => id === next);
    direction = to >= from ? 1 : -1;
    segment = next;
  }

  let types: ValueTypes | null = $state(null);
  let other = $state("");
  let anchor: HTMLButtonElement | undefined = $state();
  let datatypeList: HTMLDivElement | undefined = $state();
  const dwell = new Dwell();
  $effect(() => {
    if (!open || segment !== "Datatype") dwell.leave();
  });

  async function toggle() {
    if (!editable) return;
    open = !open;
    if (!open) return;
    segment = value.type === "Anonymous" ? "Plain" : value.type;
    const ticket = loads.next();
    const got = await load();
    if (ticket.current) types = got;
  }

  // The lists asked for an opening count only while that opening lasts.
  const loads = new Requests();
  $effect(() => {
    if (!open) loads.drop();
  });
  onDestroy(() => loads.end());

  /** Opens the popup, as a click on the tag does (the context menu's „Change Value Type…“). */
  export function openPopup() {
    if (!open) void toggle();
  }

  function pick(next: ValueTypeDto) {
    open = false;
    onchange(next);
  }

  /** Left and Right go through the segments, Up and Down through the list; only Enter or a click changes the value. The
   *  field for another language keeps its keys. */
  async function onkeydown(event: KeyboardEvent & { currentTarget: HTMLElement }) {
    if (composing(event) || event.ctrlKey || event.metaKey || event.altKey || event.target instanceof HTMLInputElement) return;
    const box = event.currentTarget;
    if (event.key === "ArrowLeft" || event.key === "ArrowRight") {
      event.preventDefault();
      const step = event.key === "ArrowRight" ? 1 : -1;
      choose(SEGMENTS[(at + step + SEGMENTS.length) % SEGMENTS.length][0]);
      await tick();
      box.querySelector<HTMLElement>('[role="tab"][aria-selected="true"]')?.focus();
      return;
    }
    const list = [...box.querySelectorAll<HTMLElement>(".topt")];
    const inForce = list.find((option) => option.classList.contains("on"));
    if ((event.key === "ArrowDown" || event.key === "ArrowUp") && inForce && !list.includes(event.target as HTMLElement)) {
      event.preventDefault();
      inForce.focus();
      return;
    }
    if (list.length > 0) arrowFocus(list, event);
  }

  const isOn = (next: ValueTypeDto) =>
    (next.type === "Language" && value.type === "Language" && next.tag === value.tag) ||
    (next.type === "Datatype" && value.type === "Datatype" && next.iri === value.iri);
</script>

<span class="vtt"
  ><TagPill
    {mark}
    bind:element={anchor}
    text={label === "" ? t("value-type-none") : label}
    none={label === ""}
    {open}
    disabled={!editable}
    title={`${label === "" ? t("value-type-without") : label}
${editable ? t("value-type-change") : t("value-type")}`}
    label={t("value-type-named", { name: label === "" ? msg("value-type-without") : label })}
    onclick={toggle}
  /></span
>
{#if open && anchor}
  <AnchoredPopup {anchor} label={t("value-type")} width={{ min: 300, max: 300 }} height={300} onclose={() => (open = false)}>
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="keys" {onkeydown}>
    <!-- Without a list beneath (IRI, None) no room beneath. -->
    <div class="seg" class:over={segment === "Language" || segment === "Datatype"} class:still={motion() === 0} role="tablist">
      <span class="slide" style:transform="translateX({at * 100}%)" aria-hidden="true"></span>
      {#each SEGMENTS as [id, name] (id)}
        <button
          type="button"
          role="tab"
          aria-selected={segment === id}
          class:on={segment === id}
          tabindex={segment === id ? 0 : -1}
          data-autofocus={segment === id ? "" : undefined}
          onclick={() => {
            choose(id);
            if (id === "Iri") pick({ type: "Iri" });
            if (id === "Plain") pick({ type: "Plain" });
          }}>{worded(name)}</button
        >
      {/each}
    </div>
    {#key segment}
      <div
        class="body"
        in:fly={{ x: 24 * direction, duration: motion() > 0 ? 160 : 0 }}
        onintroend={(event) => event.currentTarget.querySelector(".list")?.dispatchEvent(new Event("scroll"))}
      >
        {#if segment === "Language"}
          <div class="list" use:overlayScroll>
            {#each types?.languages ?? [] as tag (tag)}
              <button type="button" class="topt" class:on={isOn({ type: "Language", tag })} onclick={() => pick({ type: "Language", tag })}
                >{tag}<span class="lname">{languageName(tag)}</span></button
              >
            {/each}
          </div>
          <form
            class="other"
            onsubmit={(event) => {
              event.preventDefault();
              if (other.trim() !== "") pick({ type: "Language", tag: other.trim().replace(/^@/, "") });
            }}
          >
            <input class="in" placeholder={t("value-type-other-hint")} aria-label={t("value-type-other")} bind:value={other} />
          </form>
        {:else if segment === "Datatype"}
          <div class="list" role="listbox" aria-label={t("datatypes")} tabindex="-1" use:overlayScroll bind:this={datatypeList} onpointerleave={() => dwell.leave()}>
            {#each types?.datatypes ?? [] as datatype (datatype.iri)}
              <button
                type="button"
                class="topt"
                class:on={isOn({ type: "Datatype", iri: datatype.iri })}
                onpointermove={(event) => moved(event) && dwell.over({ type: "entity", iri: datatype.iri }, event.currentTarget)}
                onfocus={(event) => dwell.focus({ type: "entity", iri: datatype.iri }, event.currentTarget)}
                onclick={() => pick({ type: "Datatype", iri: datatype.iri })}>{datatype.name}</button
              >
            {/each}
          </div>
          <SidePopup target={dwell.target} list={datatypeList} row={dwell.row} />
        {/if}
      </div>
    {/key}
    </div>
  </AnchoredPopup>
{/if}

<style>
  /* Only for the keys: the parts lie in the popup as without it. */
  .keys {
    display: contents;
  }
  /* The pill in the row: shrinks with a dragged column. */
  .vtt {
    flex: 0 1 auto;
    min-width: 0;
    max-width: 100%;
    display: inline-flex;
    margin-top: 2px;
  }
  .list {
    overflow-y: auto;
    overscroll-behavior: none;
    min-height: 0;
  }
  .seg {
    position: relative;
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    background: var(--bg-sunken);
    border-radius: var(--radius-control);
    padding: 2px;
    flex: none;
  }
  .seg.over {
    margin-bottom: 6px;
  }
  /* The background of the chosen segment, gliding to it. */
  .slide {
    position: absolute;
    top: 2px;
    bottom: 2px;
    left: 2px;
    width: calc((100% - 4px) / 4);
    border-radius: var(--radius-pill);
    background: var(--border-field);
    transition: transform 0.18s ease;
  }
  .seg.still .slide {
    transition: none;
  }
  .seg button {
    position: relative;
    height: 24px;
    border: 0;
    border-radius: var(--radius-pill);
    background: none;
    color: var(--text-muted);
    cursor: pointer;
    font-size: var(--size-list);
    transition: color 0.18s ease;
  }
  .seg button.on {
    color: var(--text-strong);
  }
  /* The containing block of the list's scroll bar, also while it glides in (a transform makes it one): the bar stays
     beside the list, below the segments, from the start. */
  .body {
    position: relative;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .lname {
    margin-left: auto;
    padding-left: 12px;
    color: var(--text-faint);
    font-family: var(--font-ui);
    font-size: var(--size-small);
  }
  .topt {
    display: flex;
    align-items: center;
    width: 100%;
    height: 26px;
    padding: 0 8px;
    border: 0;
    background: none;
    border-radius: var(--radius-control);
    cursor: pointer;
    font-family: var(--font-mono);
    font-size: var(--size-list);
    text-align: left;
    color: var(--text);
    flex: none;
  }
  .topt:hover {
    background: var(--hover-tint);
  }
  .topt.on {
    background: var(--bg-select);
  }
  .other {
    margin-top: 6px;
  }
  .other .in {
    width: 100%;
  }
</style>
