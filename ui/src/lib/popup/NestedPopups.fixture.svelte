<!-- Test fixture: an anchored popup with another one in its content. -->
<script lang="ts">
  import AnchoredPopup from "./AnchoredPopup.svelte";

  let { anchor, closed }: { anchor: HTMLElement; closed: string[] } = $props();
</script>

<AnchoredPopup {anchor} label="Outer" focus={false} onclose={() => closed.push("outer")}>
  <AnchoredPopup {anchor} label="Inner" focus={false} onclose={() => closed.push("inner")}>
    <span>Inner</span>
  </AnchoredPopup>
</AnchoredPopup>
