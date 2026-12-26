<!--
  Loading placeholder: skeleton.ts supplies representative bars and shared row heights. `.bone` supplies the
  shimmer; motion() chooses its initial reduced-motion state. It shows after `delay` ms (default 300), also where nothing
  is animated; project opening uses delay 0.
-->
<script lang="ts">
  import { motion } from "../shell/tabbar";
  import { bones, top, type Shape } from "./skeleton";
  import { t } from "../i18n/i18n.svelte";

  /** `quiet`: what waits is said elsewhere already. */
  let { shape, delay = 300, quiet = false }: { shape: Shape; delay?: number; quiet?: boolean } = $props();

  const still = motion() === 0;
  let waited = $state(false);
  const shown = $derived(waited || delay <= 0);
  $effect(() => {
    if (delay <= 0) return;
    const timer = setTimeout(() => (waited = true), delay);
    return () => clearTimeout(timer);
  });
  // Said once the region is there: only what comes into it is read out.
  let said = $state(false);
  $effect(() => {
    if (shown) said = true;
  });
</script>

<div
  class="skeleton"
  class:shown
  class:late={delay > 0}
  role={quiet ? undefined : "status"}
  aria-label={quiet ? undefined : t("loading")}
  aria-hidden={quiet}
  style:padding-top="{top(shape)}px"
>
  <span class="sr">{#if said}{t("loading")}{/if}</span>
  {#each bones(shape) as bone, i (i)}
    <div class="b {bone.type}" aria-hidden="true" style:height="{bone.height}px" data-bone={bone.type}>
      <span class="bone" class:still style:width="{bone.width}%"></span>
    </div>
  {/each}
</div>

<style>
  .skeleton {
    /* Where the text of title rows and rows starts, as in the view. */
    --indent: 31px;
    height: 100%;
    overflow: hidden;
    opacity: 0.6;
  }
  .skeleton:not(.shown) {
    visibility: hidden;
  }
  .skeleton.late.shown {
    animation: appear 0.2s ease-out;
  }
  @keyframes appear {
    from {
      opacity: 0;
    }
    to {
      opacity: 0.6;
    }
  }
  .b {
    display: flex;
    align-items: center;
    padding: 0 var(--scroll-guard) 0 var(--indent);
  }
  .b .bone {
    height: 10px;
  }
  .b.section {
    padding-left: 12px;
    border-top: 1px solid var(--border);
  }
  .b.section:first-child {
    border-top-color: transparent;
  }
  .b.section .bone {
    height: 12px;
  }
  .b.group {
    padding-left: calc(var(--indent) - 18px);
  }
  .b.line {
    /* Clear of the line numbers. */
    padding-left: 48px;
  }
  .b.line .bone {
    height: 9px;
  }
  .b.node {
    padding-left: 26px;
  }
  .b.node .bone {
    height: 9px;
  }
</style>
