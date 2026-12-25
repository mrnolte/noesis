<!-- The link from a rule or an option to its page on the website; nothing while there is no website. -->
<script lang="ts">
  import { commands, type Message } from "./api/bindings";
  import { call } from "./api/core";
  import { t } from "./i18n/i18n.svelte";

  let {
    href,
    topic,
    onfail,
  }: {
    href: string | null;
    /** What the page is about: tells the links of a list apart. */
    topic: Message;
    onfail: (err: unknown) => void;
  } = $props();
</script>

{#if href !== null}
  <button type="button" role="link" class="learn" title={href} aria-label={t("learn-more-about", { topic })} onclick={() => void call(commands.openLink(href)).catch(onfail)}>{t("learn-more")}</button>
{/if}

<style>
  .learn {
    padding: 0;
    border: 0;
    background: none;
    color: var(--link);
    font: inherit;
    white-space: nowrap;
    cursor: pointer;
  }
  .learn:hover {
    color: var(--link-hover);
    text-decoration: underline;
  }
</style>
