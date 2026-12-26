<!--
  Previews a project-relative file path and validation checks. New ontologies also choose
  a format, ontology IRI and current-ontology status. Creation refreshes undo and opens the result.
-->
<script lang="ts">
  import { onMount } from "svelte";
  import { commands, type Message, type NamedNewFileFormat, type NewFileDto, type NewFileFormat, type NewFileKind } from "../api/bindings";
  import { call, previewChanged } from "../api/core";
  import { checkedInput, onceChecked } from "./checked.svelte";
  import { DialogAction } from "./dialogs.svelte";
  import Dialog from "./Dialog.svelte";
  import Note from "./Note.svelte";
  import Notes from "./Notes.svelte";
  import type { Workspace } from "./workspace.svelte";
  import { msg, t, worded } from "../i18n/i18n.svelte";

  let { ws, kind, folder, onclose }: { ws: Workspace; kind: NewFileKind; folder: string; onclose: () => void } = $props();

  const id = $props.id();
  const TITLES: Record<NewFileKind, Message> = { Ontology: msg("new-ontology"), Folder: msg("new-folder"), Text: msg("new-text-file"), Catalog: msg("new-catalog") };
  let formats = $state<NamedNewFileFormat[]>([]);

  // svelte-ignore state_referenced_locally
  let name = $state(kind === "Catalog" ? "catalog-v001.xml" : "");
  let format = $state<NewFileFormat>("Turtle");
  /** Whether the user chose a format; until then the core's default (its first) is chosen once the list comes. */
  let picked = $state(false);
  /** The ontology IRI the user wrote; `null` while it follows the suggestion. */
  let iri = $state<string | null>(null);
  let setCurrent = $state(true);
  const action = new DialogAction();
  let input: HTMLInputElement | undefined = $state();

  const request = $derived<NewFileDto>({
    kind,
    folder,
    name,
    format: kind === "Ontology" ? format : null,
    ontology_iri: kind === "Ontology" ? iri : null,
    set_current: kind === "Ontology" && setCurrent,
  });

  onMount(() => {
    input?.focus();
    if (kind !== "Ontology") return;
    const session = ws.session;
    // Ends with the dialog: formats or an error that come after it closed are nobody's.
    let open = true;
    commands.newFileFormats().then(
      (named) => {
        if (!open || !session.alive) return;
        formats = named;
        if (!picked && named.length > 0) format = named[0].format;
      },
      (err) => {
        if (open && session.alive) ws.report(err);
      },
    );
    return () => {
      open = false;
    };
  });

  const checked = checkedInput(
    () => request,
    (asked) => call(commands.previewNewFile(asked)),
    (err) => ws.report(err),
    120,
  );
  const preview = $derived(checked.last);
  /** Blockers only once there is a name: an empty field is no error yet. */
  const blockers = $derived((preview?.checks ?? []).filter((c) => c.blocker && !(c.code === "NameMissing" && name.trim() === "")));
  /** Only a preview of the fields as they are now lets it be created. */
  // A new ontology waits for the formats of the core: its default is the first of them.
  const ready = $derived(
    checked.current !== null && checked.current.checks.every((c) => !c.blocker) && (kind !== "Ontology" || formats.length > 0),
  );

  async function create() {
    if (!ready) return;
    // Capture the values used by the continuation before the request can close.
    const madeKind = kind;
    const session = ws.session;
    await action.run(async () => {
      const asked = request;
      const shown = checked.current;
      if (shown === null) return;
      let made;
      try {
        made = await call(commands.newFile(asked, shown.key));
      } catch (err) {
        if (!previewChanged(err)) throw err;
        // Nothing was made: the user looks at what these fields mean now.
        if (session.alive && asked === request) checked.renew();
        return;
      }
      if (!session.alive) return;
      onclose();
      await ws.loadUndo();
      if (!session.alive) return;
      ws.reveal?.(made.path);
      if (made.doc !== null) ws.openTab({ type: "ontology", doc: made.doc });
      else if (madeKind === "Text" || madeKind === "Catalog") await ws.openFile(made.path);
    }, (err) => {
      if (session.alive) ws.report(err);
    });
  }

  /** What the user entered: the default format, which comes with the formats, is no other entry. */
  const entered = $derived({ name, iri, setCurrent, format: picked ? format : null });
  const waiting = $derived(checked.pending !== null || (kind === "Ontology" && formats.length === 0));
  const entry = {
    get pending() {
      return waiting ? entered : null;
    },
  };
  // Also a warning stops it: nobody has read it yet.
  const createOnceChecked = onceChecked(entry, () => ready && checked.current?.checks.length === 0, () => void create());
</script>

<Dialog onsubmit={create} busy={action.busy} submitReady={ready} onearly={createOnceChecked} title={worded(TITLES[kind])} {onclose}>
  <div class="nf">
    <label class="field">
      <span class="lab">{t("new-name")}</span>
      <input class="in lg" bind:this={input} bind:value={name} spellcheck="false" aria-label={t("new-name")} aria-describedby="{id}-notes" placeholder={kind === "Folder" ? t("new-folder-hint") : t("new-file-hint")} />
    </label>
    {#if kind === "Ontology"}
      <div class="field">
        <span class="lab">{t("new-format")}</span>
        <div class="formats" role="radiogroup" aria-label={t("new-format")}>
          {#each formats as { format: id, name: label } (id)}
            <button type="button" class="fmt" role="radio" aria-checked={format === id} class:on={format === id} onclick={() => ((format = id), (picked = true))}>{label}</button>
          {/each}
        </div>
      </div>
      <label class="field">
        <span class="lab">{t("ontology-iri")}</span>
        <input
          class="in lg mono"
          value={iri ?? preview?.suggested_iri ?? ""}
          spellcheck="false"
          aria-label={t("ontology-iri")}
          oninput={(e) => (iri = (e.currentTarget as HTMLInputElement).value)}
        />
      </label>
      <label class="check"><input type="checkbox" bind:checked={setCurrent} /> {t("new-set-current")}</label>
    {/if}
    <div class="path">
      {t("new-creates")} <span class="mono">{preview?.path ?? "…"}</span>
    </div>
    <Notes id="{id}-notes">
      {#if checked.renewed}<Note kind="warn" small>{t("dialog-make-changed")}</Note>{/if}
      {#each blockers as check, i (i)}<Note kind="error" small>{worded(check.message)}</Note>{/each}
    </Notes>
  </div>
  {#snippet footer()}
    <button type="button" class="btn" onclick={onclose}>{t("button-cancel")}</button>
    <button type="button" class="btn pri" disabled={!ready || action.busy} onclick={() => void create()}>{t("button-create")}</button>
  {/snippet}
</Dialog>

<style>
  .nf {
    display: flex;
    flex-direction: column;
    gap: 10px;
    width: min(500px, calc(100vw - 80px));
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
  .mono {
    font-family: var(--font-mono);
    font-size: var(--size-list);
  }
  .formats {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }
  .fmt {
    height: 26px;
    padding: 0 10px;
    border: 1px solid var(--border-field);
    border-radius: var(--radius-control);
    background: none;
    color: var(--text);
    font: inherit;
    font-size: var(--size-small);
    cursor: pointer;
  }
  .fmt.on {
    background: var(--bg-select);
    border-color: transparent;
  }
  .check {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: var(--size-small);
    color: var(--text-muted);
    cursor: pointer;
  }
  .check input {
    margin: 0;
    accent-color: var(--accent);
  }
  .path {
    font-size: var(--size-small);
    color: var(--text-muted);
  }
  .path .mono {
    color: var(--text-strong);
  }
</style>
