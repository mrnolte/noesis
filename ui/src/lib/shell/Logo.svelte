<!-- Inline app logo shared by title, welcome and splash windows; CSP disallows data images. -->
<script lang="ts">
  import logo from "../../../../app/icons/Noesis.svg?raw";

  /** The height in px; the logo is upright (573 × 745). */
  let { size = 22 }: { size?: number } = $props();
</script>

<span class="logo" style:height="{size}px" aria-hidden="true">{@html logo}</span>

<style>
  .logo {
    display: inline-flex;
    flex: none;
  }
  .logo :global(svg) {
    height: 100%;
    width: auto;
  }
</style>
