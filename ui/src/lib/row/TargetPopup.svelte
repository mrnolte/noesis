<!-- Choose profiles and one core-validated description logic name. Apply writes all targets together; unchanged targets only close the popup. Targets changed elsewhere join the choice, which then needs its confirmation. -->
<script lang="ts">
  import { composing } from "../shell/keys";
  import { untrack } from "svelte";
  import { commands } from "../api/bindings";
  import AnchoredPopup from "../popup/AnchoredPopup.svelte";
  import { checkedInput } from "../shell/checked.svelte";
  import { arrowFocus } from "../shell/keynav";
  import { worded } from "../i18n/i18n.svelte";

  let {
    heading,
    current,
    anchor,
    onapply,
    onclose,
  }: {
    heading: string;
    /** The targets now, as Noesis writes them. */
    current: string[];
    anchor: HTMLElement;
    /** The targets chosen while they were `expected`; empty removes them. Only called when they differ. Gives the
     *  targets there are instead of `expected` if nothing was written for that; the popup stays open then. */
    onapply: (targets: string[], expected: string[]) => Promise<string[] | null>;
    onclose: () => void;
  } = $props();

  const PROFILES: { value: string; label: string }[] = [
    { value: "DL", label: "OWL 2 DL" },
    { value: "EL", label: "OWL 2 EL" },
    { value: "QL", label: "OWL 2 QL" },
    { value: "RL", label: "OWL 2 RL" },
  ];
  const isProfile = (t: string) => PROFILES.some((p) => p.value === t);

  const nameIn = (targets: string[]) => targets.find((t) => !isProfile(t)) ?? "";
  const alike = (a: string[], b: string[]) => a.length === b.length && a.every((t) => b.includes(t));

  /** The targets the choice was made on. */
  // svelte-ignore state_referenced_locally
  let base = $state.raw<string[]>(current);
  // svelte-ignore state_referenced_locally
  let chosen = $state<string[]>(current.filter(isProfile));
  // svelte-ignore state_referenced_locally
  let text = $state(nameIn(current));
  let changed = $state(false);
  let applying = $state(false);
  let panel: HTMLElement | undefined = $state();
  type Read = { ok: true; name: string } | { ok: false; why: string };

  async function readName(typed: string): Promise<Read> {
    try {
      const result = await commands.readLanguageTarget(typed);
      if (result.status !== "ok") return { ok: false, why: worded(result.error.message) };
      if (isProfile(result.data)) return { ok: false, why: "A Profile: Check It Above" };
      return { ok: true, name: result.data };
    } catch (err) {
      return { ok: false, why: err instanceof Error ? err.message : String(err) };
    }
  }

  const typed = $derived(text.trim());
  /** What the core reads the typed name as, or why it is none; the answer belongs to the text it was read for. */
  const checked = checkedInput(
    () => typed,
    (asked) => (asked === "" ? Promise.resolve<Read>({ ok: true, name: "" }) : readName(asked)),
    () => {},
    120,
  );
  /** Shown below the field: the latest answer, also while a changed text is read. */
  const read = $derived(typed === "" ? null : checked.last);
  /** The typed name as read for the text as it is now; `undefined` while that is no name or not read yet. */
  const name = $derived(typed === "" ? null : checked.current?.ok ? checked.current.name : undefined);
  /** The targets as chosen; `null` while the typed name is no name (or not yet read). */
  const targets = $derived(name === undefined ? null : [...PROFILES.map((p) => p.value).filter((v) => chosen.includes(v)), ...(name ? [name] : [])]);
  const same = $derived(targets !== null && alike(targets, base));

  function toggle(value: string) {
    chosen = chosen.includes(value) ? chosen.filter((c) => c !== value) : [...chosen, value];
  }

  /** Puts the choice on the targets `next`, changed elsewhere: what changed there counts, the rest stays as chosen. */
  function rebase(next: string[]) {
    if (alike(next, base)) return;
    chosen = PROFILES.map((p) => p.value).filter((v) => (next.includes(v) === base.includes(v) ? chosen : next).includes(v));
    if (typed === nameIn(base)) text = nameIn(next);
    base = next;
    changed = true;
  }

  // Only when they change: after a refused write the view may still show the targets from before.
  // svelte-ignore state_referenced_locally
  let shown = current;
  $effect(() => {
    const next = current;
    if (applying || alike(next, shown)) return;
    shown = next;
    untrack(() => rebase(next));
  });

  async function apply() {
    if (targets === null || applying) return;
    if (!same) {
      applying = true;
      const found = await onapply(targets, base);
      if (found !== null) {
        rebase(found);
        changed = true;
        applying = false;
        return;
      }
    }
    onclose();
  }

  function onkeydown(event: KeyboardEvent) {
    if (composing(event)) return;
    if (event.key === "Enter" && !(event.target instanceof HTMLButtonElement)) {
      void apply();
    } else {
      const moved = event.target instanceof HTMLButtonElement && arrowFocus([...(panel?.querySelectorAll<HTMLElement>(".mi, .in") ?? [])], event);
      if (!moved) return;
    }
    event.preventDefault();
  }
</script>

<AnchoredPopup {anchor} label={heading} {heading} width={{ min: 260, max: 260 }} {onclose}>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="tpop" bind:this={panel} {onkeydown}>
    <div class="mlab">OWL 2 Profiles</div>
    {#each PROFILES as profile (profile.value)}
      {@const on = chosen.includes(profile.value)}
      <button type="button" class="mi" role="menuitemcheckbox" aria-checked={on} onclick={() => toggle(profile.value)}
        ><span class="chk">{on ? "✓" : ""}</span>{profile.label}</button
      >
    {/each}
    <div class="msep"></div>
    <label class="mlab" for="target-name">Description Logic</label>
    <input
      id="target-name"
      class="in"
      class:bad={read !== null && !read.ok}
      bind:value={text}
      placeholder="None, e.g. ALC or SHIQ(D)"
      aria-invalid={read !== null && !read.ok}
      spellcheck="false"
    />
    <div class="read" class:bad={read !== null && !read.ok} role="status">{read === null ? "" : read.ok ? read.name : read.why}</div>
    {#if changed}
      <div class="changed" role="status">Changed Elsewhere to {base.length === 0 ? "None" : base.join(", ")}: Check the Choice and Confirm</div>
    {/if}
    <div class="foot">
      <button type="button" class="btn" onclick={onclose}>Cancel</button>
      <button type="button" class="btn pri" disabled={targets === null || applying} onclick={() => void apply()}>OK</button>
    </div>
  </div>
</AnchoredPopup>

<style>
  .tpop {
    display: flex;
    flex-direction: column;
  }
  .mlab {
    display: block;
  }
  .in {
    margin: 2px 8px 0;
    font-family: var(--font-mono);
  }
  .in.bad {
    border-color: var(--error);
  }
  .read {
    min-height: 16px;
    padding: 2px 8px 0;
    font-size: var(--size-small);
    color: var(--text-muted);
  }
  .read.bad {
    color: var(--error);
  }
  .changed {
    padding: 4px 8px 0;
    font-size: var(--size-small);
    color: var(--warning-text);
  }
  .foot {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
    padding: 6px 8px 4px;
  }
</style>
