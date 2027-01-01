<!-- An image of a document: loaded once it comes into view; until then, and where it cannot show, its text. -->
<script lang="ts">
  import { untrack } from "svelte";
  import type { Message } from "../api/bindings";
  import { messageOf } from "../api/core";
  import { Requests } from "../async/requests";
  import { msg, worded } from "../i18n/i18n.svelte";

  let { alt, src, load }: {
    alt: string;
    src: string;
    /** The address the image `src` shows from; the reason when it cannot. */
    load: (src: string) => Promise<string>;
  } = $props();

  let place: HTMLElement | undefined = $state();
  let address = $state.raw<string | null>(null);
  let why = $state.raw<Message | null>(null);
  const requests = new Requests();

  $effect(() => {
    const wanted = src;
    if (!place) return;
    address = null;
    why = null;
    const sight = new IntersectionObserver((entries) => {
      if (!entries.some((entry) => entry.isIntersecting)) return;
      sight.disconnect();
      const ticket = requests.next();
      untrack(() => load(wanted)).then(
        (found) => {
          if (ticket.current) address = found;
        },
        (err) => {
          if (ticket.current) why = messageOf(err);
        },
      );
    });
    sight.observe(place);
    return () => {
      sight.disconnect();
      requests.drop();
    };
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
