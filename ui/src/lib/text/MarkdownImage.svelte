<!-- An image of a document: loaded once it comes into view; until then, and where it cannot show, its text. -->
<script lang="ts">
  import type { Message } from "../api/bindings";
  import { msg, worded } from "../i18n/i18n.svelte";
  import type { MarkdownImages } from "./markdownimages";

  let { alt, src, images }: {
    alt: string;
    src: string;
    images: MarkdownImages;
  } = $props();

  let place: HTMLElement | undefined = $state();
  let address = $state.raw<string | null>(null);
  let why = $state.raw<Message | null>(null);
  const source = $derived(src);

  $effect.pre(() => {
    if (!place) return;
    address = null;
    why = null;
    return images.watch(source, place, (result) => {
      if (typeof result === "string") {
        why = null;
        address = result;
      } else why = result;
    });
  });
</script>

<span bind:this={place}>{#if why}{alt || src} <span class="why">({worded(why)})</span>{:else if address !== null}<img
      {alt}
      src={address}
      onerror={() => (why = msg("markdown-image-damaged"))}
    />{:else}{alt || src}{/if}</span>

<style>
  img {
    max-width: 100%;
    vertical-align: middle;
  }
  .why {
    color: var(--text-muted);
  }
</style>
