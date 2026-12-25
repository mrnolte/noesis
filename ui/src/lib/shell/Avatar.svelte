<!-- Project initials on a stable color derived from its name. -->
<script lang="ts">
  import { avatarColor, initials } from "./recent";

  let { name, size = "md" }: { name: string; size?: "sm" | "md" | "lg" } = $props();
  const color = $derived(avatarColor(name));
</script>

<span class="pav {size}" style:background={color.ground} style:color="var({color.letter})" aria-hidden="true">{initials(name)}</span>

<style>
  .pav {
    width: 20px;
    height: 20px;
    border-radius: var(--radius-control);
    font-size: 10px;
    font-weight: 700;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
  }
  .pav.sm {
    width: 16px;
    height: 16px;
    font-size: 8px;
    border-radius: var(--radius-pill);
  }
  .pav.lg {
    width: 30px;
    height: 30px;
    font-size: 12px;
    border-radius: var(--radius-popup);
  }
</style>
