<!-- Shared fractional or indeterminate progress bar. The caller supplies size; reduced motion removes animation. -->
<script lang="ts">
  let {
    value,
    label,
    track = true,
  }: {
    /** The fraction done, 0 to 1; `null` when the task cannot tell. */
    value: number | null;
    /** What it is the progress of; without one the bar is decoration (the caller names it). */
    label?: string;
    /** Whether the part not done shows as a track. */
    track?: boolean;
  } = $props();

  // 100 % only once all is done: a fraction just short of it rounds down to 99.
  const percent = $derived.by(() => {
    if (value === null) return null;
    const fraction = Math.min(1, Math.max(0, value));
    return fraction < 1 ? Math.min(99, Math.round(fraction * 100)) : 100;
  });
</script>

<span
  class="pbar"
  class:track
  class:indet={percent === null}
  role={label ? "progressbar" : undefined}
  aria-label={label}
  aria-valuemin={label ? 0 : undefined}
  aria-valuemax={label ? 100 : undefined}
  aria-valuenow={label && percent !== null ? percent : undefined}
  title={label ? (percent === null ? `${label}…` : `${label}… ${percent} %`) : undefined}
>
  <span class="fill" style:width={percent === null ? undefined : `${percent}%`}></span>
</span>

<style>
  .pbar {
    position: relative;
    display: block;
    width: 100%;
    height: 100%;
    overflow: hidden;
    border-radius: inherit;
  }
  .pbar.track {
    background: var(--bg-control);
  }
  .fill {
    position: absolute;
    top: 0;
    bottom: 0;
    left: 0;
    border-radius: inherit;
    /* A lighter band moves over the filled part. */
    background: linear-gradient(
        90deg,
        transparent 0%,
        color-mix(in srgb, white 45%, transparent) 50%,
        transparent 100%
      )
      no-repeat,
      var(--accent);
    background-size: 40% 100%, 100% 100%;
    animation: sheen 1.8s linear infinite;
    transition: width 0.3s ease;
  }
  @keyframes sheen {
    from {
      background-position: -67% 0, 0 0;
    }
    to {
      background-position: 167% 0, 0 0;
    }
  }
  /* Without a fraction a part glides across, slowly enough not to draw the eye. */
  .indet .fill {
    width: 30%;
    background: var(--accent);
    animation: glide 2.6s cubic-bezier(0.45, 0, 0.55, 1) infinite;
    transition: none;
  }
  @keyframes glide {
    from {
      left: -30%;
    }
    to {
      left: 100%;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .fill {
      background: var(--accent);
    }
    .indet .fill {
      left: 0;
      width: 100%;
      opacity: 0.5;
    }
  }
  :global(:root[data-motion="off"]) .fill {
    background: var(--accent);
  }
  :global(:root[data-motion="off"]) .indet .fill {
    left: 0;
    width: 100%;
    opacity: 0.5;
  }
</style>
