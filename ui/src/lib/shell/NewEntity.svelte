<!--
  Creates an entity in the ontology the settings name for its kind, else the current one, or in the one chosen
  here. Context can fix its kind and parent. The core previews generated/custom IRIs, axioms and checks; creation opens its tab.
-->
<script lang="ts" module>
  /** Preview expansion is shared by dialog instances for this session. */
  let axiomsOpen = $state(false);
</script>

<script lang="ts">
  import { onMount } from "svelte";
  import { setPlanned } from "../popup/answers";
  import { commands, type EntityKindDto, type NewEntityDto } from "../api/bindings";
  import { call, previewChanged } from "../api/core";
  import { icons } from "../icons";
  import { irisInTokens, withNames } from "../names.svelte";
  import Tokens from "../row/Tokens.svelte";
  import { badgeLetter, KIND_ORDER, kindLabel } from "../kinds";
  import { newEntityTitle } from "../tools/menus";
  import { checkedInput, onceChecked } from "./checked.svelte";
  import { DialogAction } from "./dialogs.svelte";
  import Dialog from "./Dialog.svelte";
  import Note from "./Note.svelte";
  import Notes from "./Notes.svelte";
  import PickPopup from "./PickPopup.svelte";
  import type { NewEntityContext, Workspace } from "./workspace.svelte";
  import { around, GAP, oneOf, t, worded } from "../i18n/i18n.svelte";

  let { ws, context, onclose }: { ws: Workspace; context: NewEntityContext; onclose: () => void } = $props();

  // svelte-ignore state_referenced_locally
  let kind = $state<EntityKindDto>(context.kind);
  const id = $props.id();
  let name = $state("");
  /** The IRI the user wrote; `null` while it follows the name. */
  let edited = $state<string | null>(null);
  const action = new DialogAction();
  let input: HTMLInputElement | undefined = $state();

  const parent = $derived(context.type === "below" ? context.parent : null);
  const title = $derived(newEntityTitle(context.type === "below" ? context : { type: "kind", kind }));
  /** The ontology chosen; `null` for the one the core takes: that of the settings for the kind, else the current one. */
  let chosen = $state<number | null>(null);
  let choosing = $state(false);
  let pickAnchor: HTMLButtonElement | undefined = $state();
  /** The editable ontologies it can go to. */
  const ontologies = $derived(ws.infos().filter((info) => ws.documents.get(info.id)?.editable ?? info.origin.type === "Project"));
  const docName = (doc: number) => ws.documents.get(doc)?.name ?? ws.fileName(doc);
  const request = $derived<NewEntityDto>({ kind, name, iri: edited, parent, doc: chosen, created: null });

  onMount(() => input?.focus());

  // The preview follows the fields, a little after the last key.
  const checked = checkedInput(
    () => request,
    (asked) => withNames(call(commands.previewNewEntity(asked)), ({ axioms }) => axioms.flatMap((tokens) => [...irisInTokens(tokens)])),
    (err) => ws.report(err),
    150,
  );
  const preview = $derived(checked.last);

  const iri = $derived(edited ?? preview?.generated_shown ?? "");

  // Popup references can inspect the proposed entity before it exists: only one the core previewed for the fields
  // as they are now, so that an IRI never goes with a name it was not made from.
  $effect(() => {
    const current = checked.current;
    const asked = request;
    const full = current?.iri;
    if (!current || !full || asked.name.trim() === "") return;
    const doc = current.doc ?? null;
    setPlanned(full, {
      iri: full,
      kind: asked.kind,
      name: asked.name.trim(),
      doc: doc === null ? null : { id: doc, name: docName(doc) },
      axioms: current.axioms,
    });
    return () => setPlanned(full, null);
  });
  const generate = $derived(edited === null);

  /** Ticked: the IRI follows the name again; unticked: it starts from what it shows. */
  function setGenerate(on: boolean) {
    edited = on ? null : (preview?.generated_shown ?? "");
  }
  const blockers = $derived(preview?.checks.filter((c) => c.blocker) ?? []);
  const warnings = $derived(preview?.checks.filter((c) => !c.blocker) ?? []);
  /** Blockers only once there is a name: an empty field is no error yet. */
  const shownBlockers = $derived(name.trim() === "" && edited === null ? blockers.filter((b) => b.code !== "NameMissing") : blockers);
  /** Only a preview of the fields as they are now lets it be created. */
  const ready = $derived(checked.current !== null && checked.current.checks.every((c) => !c.blocker));
  /** Where it goes; `null` if that is to be chosen. */
  const target = $derived(chosen ?? (preview ? preview.doc : ws.current));

  async function create() {
    if (!ready) return;
    // Capture the values used by the continuation before the request can close.
    const madeKind = kind;
    const title = name.trim();
    const session = ws.session;
    await action.run(async () => {
      const asked = request;
      const shown = checked.current;
      if (shown === null) return;
      let made;
      try {
        // The time shown is the one written.
        made = await call(commands.newEntity({ ...asked, created: shown.created }, shown.revision, shown.key));
      } catch (err) {
        if (!previewChanged(err)) throw err;
        // Nothing was made: the user looks at what these fields mean now.
        if (session.alive && asked === request) checked.renew();
        return;
      }
      if (!session.alive) return;
      onclose();
      ws.lastKind = madeKind;
      ws.openTab({ type: "entity", iri: made.iri }, title, madeKind);
      ws.lists?.selectInEntities(made.iri, false);
    }, (err) => {
      if (session.alive) ws.report(err);
    });
  }

  // Also a warning stops it: nobody has read it yet.
  const createOnceChecked = onceChecked(checked, () => ready && warnings.length === 0, () => void create());

</script>

<Dialog onsubmit={create} busy={action.busy} submitReady={ready} onearly={createOnceChecked} {title} {onclose}>
  {#snippet head()}
    {#if context.type === "below"}
      {@const [before, between, after] = around("kind-new-below-badged", { kind: oneOf(kind), badge: GAP, name: GAP })}
      {before}<span class="kb kb-{kind}" aria-hidden="true">{badgeLetter(kind)}</span>{between}<span
        class="ref k-{kind}"
        data-ref={context.parent}
        data-kind={kind}>{context.name}</span
      >{after}
    {:else}
      {@const [before, after] = around("kind-new-badged", { kind: oneOf(kind), badge: GAP })}
      {before}<span class="kb kb-{kind}" aria-hidden="true">{badgeLetter(kind)}</span>{after}
    {/if}
  {/snippet}
  <div class="ne">
    {#if context.type === "any"}
      <div class="kinds" role="radiogroup" aria-label={t("new-kind")}>
        {#each KIND_ORDER as k (k)}
          <button type="button" class="kind" role="radio" aria-checked={kind === k} class:on={kind === k} title={kindLabel(k)} onclick={() => (kind = k)}
            ><span class="kb kb-{k}" aria-hidden="true">{badgeLetter(k)}</span>{kindLabel(k)}</button
          >
        {/each}
      </div>
    {/if}
    <label class="field">
      <span class="lab">{t("new-name")}</span>
      <input class="in lg" bind:this={input} bind:value={name} spellcheck="false" placeholder={t("new-name-hint")} aria-label={t("new-name")} aria-describedby="{id}-notes" />
    </label>
    <div class="field">
      <span class="lab">{t("iri")}</span>
      <input
        class="in iri-in"
        class:fixed={generate}
        value={iri}
        readonly={generate}
        tabindex={generate ? -1 : 0}
        spellcheck="false"
        aria-label={t("iri")}
        data-tip={checked.current?.iri || undefined}
        oninput={(e) => (edited = (e.currentTarget as HTMLInputElement).value)}
      />
      <label class="gen"><input type="checkbox" checked={generate} onchange={(e) => setGenerate((e.currentTarget as HTMLInputElement).checked)} /> {t("new-generate")}</label>
    </div>
    <div class="into">
      {t("new-in")}
      <button
        type="button"
        class="pick"
        aria-expanded={choosing}
        aria-haspopup="listbox"
        id="{id}-pick"
        aria-label={t("ontology-target")}
        aria-labelledby="{id}-pick {id}-chosen"
        bind:this={pickAnchor}
        title={t("new-choose")}
        disabled={ontologies.length === 0}
        onclick={() => (choosing = !choosing)}
        ><span class="chosen" id="{id}-chosen">{#if target !== null && target !== undefined}<span class="od {ws.tagClass(target)}"></span><span class="ont strong">{docName(target)}</span>
          {#if target === ws.current}<span class="muted">{t("new-current")}</span>{/if}{:else}<span class="muted">{t(ws.current === null ? "new-no-current" : "new-choose")}</span>{/if}</span><span class="car"
          >{@html icons.caretDown}</span
        ></button
      >
    </div>
    {#if choosing && pickAnchor}
      <PickPopup
        heading={t("new-create-in")}
        targets={ontologies.map((info) => ({
          id: info.id,
          name: docName(info.id),
          tag: ws.tagClass(info.id),
          on: target === info.id,
          note: info.id === ws.current ? t("ontology-current") : undefined,
        }))}
        extra={[]}
        anchor={pickAnchor}
        onpick={(item) => (chosen = item.id)}
        onclose={() => {
          choosing = false;
          pickAnchor?.focus();
        }}
      />
    {/if}
    {#if preview && preview.axioms.length > 0 && name.trim() !== ""}
      <div class="ax">
        <button type="button" class="fold" aria-expanded={axiomsOpen} onclick={() => (axiomsOpen = !axiomsOpen)}
          ><span class="car" class:rot={axiomsOpen}>{@html icons.caretRight}</span>{t("axioms-count", { count: preview.axioms.length })}</button
        >
        {#if axiomsOpen}
          <ul class="axioms" aria-label={t("axioms")}>
            {#each preview.axioms as tokens, i (i)}
              <li><Tokens {tokens} /></li>
            {/each}
          </ul>
        {/if}
      </div>
    {/if}
    <Notes id="{id}-notes">
      {#if checked.renewed}<Note kind="warn" small>{t("dialog-make-changed")}</Note>{/if}
      {#each shownBlockers as check, i (i)}<Note kind="error" small>{worded(check.message)}</Note>{/each}
      {#each warnings as check, i (i)}<Note kind="warn" small>{worded(check.message)}</Note>{/each}
    </Notes>
  </div>
  {#snippet footer()}
    <button type="button" class="btn" onclick={onclose}>{t("button-cancel")}</button>
    <button type="button" class="btn pri" disabled={!ready || action.busy} onclick={() => void create()}>{t("button-create")}</button>
  {/snippet}
</Dialog>

<style>
  .ne {
    display: flex;
    flex-direction: column;
    gap: 10px;
    width: min(520px, calc(100vw - 80px));
  }
  .kinds {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }
  .kind {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 26px;
    padding: 0 8px 0 4px;
    border: 1px solid var(--border-field);
    border-radius: var(--radius-control);
    background: none;
    color: var(--text);
    font: inherit;
    font-size: var(--size-small);
    cursor: pointer;
  }
  .kind.on {
    background: var(--bg-select);
    border-color: transparent;
  }
  .field {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .lab {
    font-size: var(--size-small);
    color: var(--text-muted);
  }
  .fold {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    padding: 0;
    border: 0;
    background: none;
    color: var(--text-muted);
    font: inherit;
    font-size: var(--size-small);
    cursor: pointer;
  }
  .car {
    display: inline-flex;
    transition: transform 0.15s ease;
  }
  .car :global(svg) {
    width: 10px;
    height: 10px;
  }
  .car.rot {
    transform: rotate(90deg);
  }
  .ax {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 4px;
  }
  .ax .axioms {
    align-self: stretch;
  }
  /* Generated IRIs remain selectable text without an editable field frame. */
  .iri-in {
    font-family: var(--font-mono);
    font-size: var(--size-small);
    color: var(--text);
  }
  .iri-in.fixed {
    border-color: transparent;
    padding-left: 0;
    color: var(--text-faint);
    cursor: default;
  }
  .iri-in.fixed:focus {
    border-color: transparent;
    box-shadow: none;
  }
  .gen {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: var(--size-small);
    color: var(--text-muted);
    cursor: pointer;
  }
  .gen input {
    height: auto;
    margin: 0;
    accent-color: var(--accent);
  }
  .into {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: var(--size-small);
    color: var(--text-muted);
  }
  .pick {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 24px;
    padding: 0 6px;
    margin-left: -6px;
    border: 0;
    border-radius: var(--radius-control);
    background: none;
    color: inherit;
    font: inherit;
    cursor: pointer;
  }
  .chosen {
    display: contents;
  }
  .pick:hover:not(:disabled) {
    background: var(--hover-tint);
  }
  .pick .car {
    color: var(--text-faint);
  }
  .muted {
    color: var(--text-faint);
  }
  .axioms {
    margin: 0;
    padding: 8px 10px;
    list-style: none;
    border-radius: var(--radius-control);
    background: var(--bg-hover);
    font-family: var(--font-mono);
    font-size: var(--size-list);
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
</style>
