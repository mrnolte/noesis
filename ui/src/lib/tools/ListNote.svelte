<!--
  One line above a list, read out when it appears: why something asked for is not in it, with a way to change that.
-->
<script lang="ts">
  let { text, button, onclick }: { text: string; button?: string; onclick?: () => void } = $props();
</script>

<div class="note" role="status">
  <span class="what" title={text}>{text}</span>
  {#if button}<button type="button" class="link" {onclick}>{button}</button>{/if}
</div>

<style>
  .note {
    flex: none;
    display: flex;
    align-items: center;
    gap: 8px;
    height: 26px;
    padding: 0 12px;
    color: var(--text-muted);
    font-size: var(--size-small);
  }
  .what {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .link {
    flex: none;
    padding: 0;
    border: 0;
    background: none;
    color: var(--link);
    font: inherit;
    white-space: nowrap;
    cursor: pointer;
  }
  .link:hover {
    color: var(--link-hover);
    text-decoration: underline;
  }
</style>
