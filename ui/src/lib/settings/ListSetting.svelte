<!-- The control of a list or table option: its entries, each with the fields of its form. -->
<script lang="ts">
  import { commands, type NameSourceDto, type SettingSpecDto } from "../api/bindings";
  import { call } from "../api/core";
  import { t, worded } from "../i18n/i18n.svelte";
  import { languageName } from "../i18n/languageName";
  import { checkedInput } from "../shell/checked.svelte";
  import { type EditedLayer, type SettingsDraft } from "./draft.svelte";
  import { sourceText } from "./entries";
  import ListEditor from "./ListEditor.svelte";
  import NameSourceFields from "./NameSourceFields.svelte";

  let {
    draft,
    spec,
    layer,
    disabled,
    labelledby,
    describedby,
    files,
  }: {
    draft: SettingsDraft;
    spec: SettingSpecDto;
    layer: EditedLayer;
    disabled: boolean;
    labelledby: string;
    describedby: string;
    /** The names of the files of the project's own ontologies. */
    files: string[];
  } = $props();

  const id = $props.id();
  const value = $derived(draft.valueOn(spec, layer));
  const faults = $derived(draft.faults(spec.key, layer));
  const fault = (at: number) => {
    const why = faults.get(at);
    return why ? worded(draft.named(why)) : null;
  };

  /** The paths to look for in the project, if it is a list of files. */
  const paths = $derived.by(() => {
    // Files come and go: what the settings say is read again then.
    void draft.state;
    return spec.kind === "files" && value?.type === "List" ? value.value : [];
  });
  const found = checkedInput(
    () => paths,
    async (asked) => {
      const there = asked.length === 0 ? [] : await call(commands.entriesWithFile(spec.key, asked));
      return new Set(asked.filter((_, at) => !there[at]));
    },
    // Without a project there is nothing to look for.
    () => {},
    150,
  );
  const hint = (entry: string) => (found.last?.has(entry) ? t("settings-no-such-file") : null);
  const shared = $derived({ labelledby, describedby, disabled, fault });
  const label = (at: number) => t("list-entry", { option: spec.title, at: String(at) });

  const cleanText = (text: string) => text.trim() || null;
  const cleanPair = ([name, of]: [string, string]): [string, string] | null => (name.trim() || of.trim() ? [name.trim(), of.trim()] : null);
  function cleanSource(source: NameSourceDto): NameSourceDto {
    const trimmed = <L extends { type: string; value?: string }>(lang: L): L => (lang.type === "Tag" ? { ...lang, value: lang.value?.trim() } : lang);
    if (source.type === "Label" || source.type === "PrefLabel") return { type: source.type, value: trimmed(source.value) };
    if (source.type === "Property") return { type: "Property", value: { iri: source.value.iri.trim(), lang: trimmed(source.value.lang) } };
    return source;
  }
</script>

{#if value?.type === "Names"}
  <ListEditor
    {...shared}
    value={value.value}
    blank={(): NameSourceDto => ({ type: "Label", value: { type: "Project" } })}
    clean={cleanSource}
    named={sourceText}
    onchange={(value) => draft.set(spec, layer, { type: "Names", value })}
  >
    {#snippet row({ entry, set, place, bad, describedby })}
      <NameSourceFields value={entry} label={label(place)} {disabled} {bad} {describedby} onchange={set} />
    {/snippet}
  </ListEditor>
{:else if value?.type === "Map"}
  <ListEditor
    {...shared}
    value={value.value}
    blank={(): [string, string] => ["", ""]}
    clean={cleanPair}
    named={([name]) => name.trim() || t("list-new")}
    onchange={(value) => draft.set(spec, layer, { type: "Map", value })}
  >
    {#snippet row({ entry: [name, of], set, place, bad, describedby })}
      <input
        class="in"
        class:bad
        value={name}
        list={spec.kind === "namespaces" ? `${id}-files` : undefined}
        placeholder={spec.kind === "namespaces" ? t("namespaces-ontology") : t("list-name")}
        {disabled}
        spellcheck="false"
        autocomplete="off"
        aria-label={spec.kind === "namespaces" ? t("namespaces-ontology-of", { row: label(place) }) : t("list-name-of", { row: label(place) })}
        aria-invalid={bad}
        aria-describedby={describedby}
        oninput={(e) => set([e.currentTarget.value, of])}
      />
      <input
        class="in wide"
        class:bad
        value={of}
        placeholder={spec.kind === "namespaces" ? "http://example.org/ontology#" : t("list-value")}
        {disabled}
        spellcheck="false"
        autocomplete="off"
        aria-label={spec.kind === "namespaces" ? t("namespaces-namespace-of", { row: label(place) }) : t("list-value-of", { row: label(place) })}
        aria-invalid={bad}
        aria-describedby={describedby}
        oninput={(e) => set([name, e.currentTarget.value])}
      />
    {/snippet}
  </ListEditor>
  {#if spec.kind === "namespaces"}
    <datalist id="{id}-files">{#each files as file (file)}<option value={file}></option>{/each}</datalist>
  {/if}
{:else if value?.type === "List"}
  <ListEditor
    {...shared}
    value={value.value}
    blank={() => ""}
    clean={cleanText}
    {hint}
    named={(entry) => entry.trim() || t("list-new")}
    onchange={(value) => draft.set(spec, layer, { type: "List", value })}
  >
    {#snippet row({ entry, set, place, bad, describedby })}
      <input
        class="in"
        class:tag={spec.kind === "languages"}
        class:wide={spec.kind !== "languages"}
        class:bad
        value={entry}
        {disabled}
        spellcheck="false"
        autocomplete="off"
        aria-label={label(place)}
        aria-invalid={bad}
        aria-describedby={describedby}
        oninput={(e) => set(e.currentTarget.value)}
      />
      {#if spec.kind === "languages"}<span class="is">{languageName(entry.trim())}</span>{/if}
    {/snippet}
  </ListEditor>
{/if}

<style>
  .in {
    flex: 1 1 140px;
    font-family: var(--font-mono);
  }
  .in.wide {
    flex-grow: 2;
    flex-basis: 200px;
  }
  .in.tag {
    flex: none;
    width: 110px;
  }
  .in.bad {
    border-color: var(--error);
  }
  .is {
    color: var(--text-faint);
    font-size: var(--size-list);
  }
</style>
