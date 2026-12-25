<!-- The control of a list or table option: its entries, each with the fields of its form. -->
<script lang="ts">
  import { commands, type NameSourceDto, type SettingSpecDto } from "../api/bindings";
  import { call } from "../api/core";
  import { foreign, t, worded } from "../i18n/i18n.svelte";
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

  /** The paths to look for in the project, if it is a list of files. They are looked for again with every reading of
   *  the settings, which also follows files that come and go. */
  const asked = $derived({ paths: spec.kind === "files" && value?.type === "List" ? value.value : [], state: draft.state });
  const found = checkedInput(
    () => asked,
    async ({ paths }) => {
      const there = paths.length === 0 ? [] : await call(commands.entriesWithFile(spec.key, paths));
      return new Set(paths.filter((_, at) => !there[at]));
    },
    (err) => draft.report(err),
    150,
  );
  const hint = (entry: string) => (found.last?.has(entry) ? t("settings-no-such-file") : null);
  const shared = $derived({ labelledby, describedby, disabled, fault });
  const label = (at: number) => t("list-entry", { option: spec.title, at: String(at) });

  type Field = "name" | "value" | "ontology" | "namespace" | "first-id" | "kind" | "case";
  /** What the two fields of a row of a table are for. */
  const FORMS: Partial<Record<string, { name: Field; value: Field }>> = {
    namespaces: { name: "ontology", value: "namespace" },
    "first-ids": { name: "ontology", value: "first-id" },
    "kind-cases": { name: "kind", value: "case" },
    "kind-ontologies": { name: "kind", value: "ontology" },
  };
  const form = $derived(FORMS[spec.kind] ?? { name: "name" as const, value: "value" as const });
  const NAMED = {
    name: "list-name-of",
    value: "list-value-of",
    ontology: "namespaces-ontology-of",
    namespace: "namespaces-namespace-of",
    "first-id": "list-first-id-of",
    kind: "list-kind-of",
    case: "list-case-of",
  } as const;
  /** What stands in an empty field. */
  const HINTS = $derived<Record<Field, string>>({
    name: t("list-name"),
    value: t("list-value"),
    ontology: t("namespaces-ontology"),
    namespace: "http://example.org/ontology#",
    "first-id": "MFG_0000001",
    kind: t("list-kind"),
    case: t("list-case"),
  });
  /** One field of a row: a choice, or a text with suggestions of the list `list`. */
  interface Part {
    value: string;
    label: string;
    hint: string;
    list: string | undefined;
    choices: SettingSpecDto["choices"];
    bad: boolean;
    describedby: string | undefined;
    set: (value: string) => void;
  }

  const cleanText = (text: string) => text.trim() || null;
  const cleanPair = ([name, of]: [string, string]): [string, string] | null => (name.trim() || of.trim() ? [name.trim(), of.trim()] : null);
  function cleanSource(source: NameSourceDto): NameSourceDto {
    const trimmed = <L extends { type: string; value?: string }>(lang: L): L => (lang.type === "Tag" ? { ...lang, value: lang.value?.trim() } : lang);
    if (source.type === "Label" || source.type === "PrefLabel") return { type: source.type, value: trimmed(source.value) };
    if (source.type === "Property") return { type: "Property", value: { iri: source.value.iri.trim(), lang: trimmed(source.value.lang) } };
    return source;
  }
</script>

{#snippet part({ value, label, hint, list, choices, bad, describedby, set }: Part)}
  {#if choices.length > 0}
    <select class="in" class:bad {value} {disabled} aria-label={label} aria-invalid={bad} aria-describedby={describedby} onchange={(e) => set(e.currentTarget.value)}>
      {#if !choices.some((choice) => choice.value === value)}<option {value} disabled>{value || hint}</option>{/if}
      {#each choices as choice (choice.value)}<option value={choice.value}>{worded(choice.label)}</option>{/each}
    </select>
  {:else}
    <input
      class="in wide"
      class:bad
      {value}
      {list}
      placeholder={hint}
      {disabled}
      spellcheck="false"
      autocomplete="off"
      aria-label={label}
      aria-invalid={bad}
      aria-describedby={describedby}
      oninput={(e) => set(e.currentTarget.value)}
    />
  {/if}
{/snippet}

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
    named={([name]) => worded(spec.names.find((choice) => choice.value === name)?.label ?? foreign(name.trim() || t("list-new")))}
    onchange={(value) => draft.set(spec, layer, { type: "Map", value })}
  >
    {#snippet row({ entry: [name, of], set, place, bad, describedby })}
      {@const names = { value: name, list: form.name === "ontology" ? `${id}-files` : undefined, set: (name: string) => set([name, of]) }}
      {@const values = { value: of, list: form.value === "ontology" ? `${id}-files` : undefined, set: (of: string) => set([name, of]) }}
      {@render part({ ...names, label: t(NAMED[form.name], { row: label(place) }), hint: HINTS[form.name], choices: spec.names, bad, describedby })}
      {@render part({ ...values, label: t(NAMED[form.value], { row: label(place) }), hint: HINTS[form.value], choices: spec.choices, bad, describedby })}
    {/snippet}
  </ListEditor>
  {#if form.name === "ontology" || form.value === "ontology"}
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
