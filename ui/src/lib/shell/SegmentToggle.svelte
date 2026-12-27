<!-- Segmented options shared by editor/source and Language controls. The selection background slides between buttons. -->
<script lang="ts" generics="T extends string">
  import { motion, segmentCorners } from "./tabbar";

  let {
    label,
    options,
    value,
    onchange,
  }: {
    label: string;
    options: { value: T; icon: string; label: string; title: string }[];
    value: T;
    onchange: (value: T) => void;
  } = $props();

  const at = $derived(Math.max(0, options.findIndex((o) => o.value === value)));
  const corners = $derived(segmentCorners(at, options.length));
</script>

<span class="seg" role="group" aria-label={label}>
  <span
    class="slide"
    class:still={motion() === 0}
    style:width="{100 / Math.max(1, options.length)}%"
    style:transform="translateX({at * 100}%)"
    style:border-radius={corners}
    aria-hidden="true"
  ></span>
  {#each options as option (option.value)}
    <button
      type="button"
      class="ib sm"
      class:on={option.value === value}
      aria-pressed={option.value === value}
      title={option.title}
      aria-label={option.label}
      onclick={() => onchange(option.value)}>{@html option.icon}</button
    >
  {/each}
</span>

<style>
  .seg {
    position: relative;
    display: inline-flex;
    gap: 0;
    flex: none;
  }
  /* The background of the chosen button; the buttons themselves have none when chosen. */
  .slide {
    position: absolute;
    top: 0;
    left: 0;
    height: 100%;
    background: var(--toggle-on);
    transition:
      transform 0.18s ease,
      border-radius 0.18s ease;
    pointer-events: none;
  }
  .slide.still {
    transition: none;
  }
  /* As wide as a target of the pointer has to be, as they touch. */
  .seg .ib {
    position: relative;
    width: 24px;
    transition: color 0.18s ease;
  }
  .seg .ib.on {
    background: transparent;
  }
  .seg .ib.on:hover {
    background: var(--hover-tint);
  }
  /* The slide is the first child: the buttons follow. Inner corners are square. */
  .seg .ib:not(:last-child) {
    border-top-right-radius: 0;
    border-bottom-right-radius: 0;
  }
  .seg .ib:not(:nth-child(2)) {
    border-top-left-radius: 0;
    border-bottom-left-radius: 0;
  }
</style>
