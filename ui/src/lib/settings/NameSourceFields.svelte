<!-- A source of names: what gives the name and, of the literals of an annotation property, which language. -->
<script lang="ts">
  import type { NameLangDto, NameSourceDto } from "../api/bindings";
  import { t } from "../i18n/i18n.svelte";
  import { languageName } from "../i18n/languageName";
  import { langText, sourceText } from "./entries";

  let {
    value,
    label,
    disabled,
    bad,
    describedby,
    onchange,
  }: {
    value: NameSourceDto;
    /** What the row is called; its fields add what they hold. */
    label: string;
    disabled: boolean;
    bad: boolean;
    describedby: string;
    onchange: (value: NameSourceDto) => void;
  } = $props();

  const SOURCES = ["Label", "PrefLabel", "Property", "Fragment", "Prefixed", "Iri"] as const;
  const LANGS = ["Project", "Untagged", "Interface", "System", "Any", "Tag"] as const;

  const lang = $derived<NameLangDto | null>(value.type === "Property" ? value.value.lang : value.type === "Label" || value.type === "PrefLabel" ? value.value : null);

  function chooseSource(type: string) {
    const of = lang ?? { type: "Project" };
    if (type === "Label" || type === "PrefLabel") onchange({ type, value: of });
    else if (type === "Property") onchange({ type, value: { iri: "", lang: of } });
    else if (type === "Fragment" || type === "Prefixed" || type === "Iri") onchange({ type });
  }
  function setLang(next: NameLangDto) {
    if (value.type === "Property") onchange({ type: "Property", value: { ...value.value, lang: next } });
    else if (value.type === "Label" || value.type === "PrefLabel") onchange({ type: value.type, value: next });
  }
  function chooseLang(type: string) {
    if (type === "Tag") setLang({ type, value: "" });
    else if (type === "Project" || type === "Untagged" || type === "Interface" || type === "System" || type === "Any") setLang({ type });
  }
  const example = (type: (typeof SOURCES)[number]): NameSourceDto =>
    type === "Property" ? { type, value: { iri: "", lang: { type: "Untagged" } } } : type === "Label" || type === "PrefLabel" ? { type, value: { type: "Untagged" } } : { type };
</script>

<select class="in" value={value.type} {disabled} aria-label={t("names-source", { row: label })} aria-invalid={bad} aria-describedby={describedby} onchange={(e) => chooseSource(e.currentTarget.value)}>
  {#if value.type === "Unread"}<option value="Unread">{value.value}</option>{/if}
  {#each SOURCES as type (type)}<option value={type}>{type === "Property" ? t("names-property") : sourceText(example(type), false)}</option>{/each}
</select>
{#if value.type === "Property"}
  <input
    class="in iri"
    class:bad
    value={value.value.iri}
    placeholder={t("names-property-iri")}
    {disabled}
    spellcheck="false"
    autocomplete="off"
    aria-label={t("names-property-of", { row: label })}
    aria-invalid={bad}
    aria-describedby={describedby}
    oninput={(e) => onchange({ type: "Property", value: { iri: e.currentTarget.value, lang: lang ?? { type: "Untagged" } } })}
  />
{/if}
{#if lang !== null}
  <select class="in" value={lang.type} {disabled} aria-label={t("names-language", { row: label })} aria-describedby={describedby} onchange={(e) => chooseLang(e.currentTarget.value)}>
    {#each LANGS as type (type)}<option value={type}>{type === "Tag" ? t("names-tag") : langText({ type })}</option>{/each}
  </select>
  {#if lang.type === "Tag"}
    <input
      class="in tag"
      class:bad
      value={lang.value}
      placeholder="en"
      {disabled}
      spellcheck="false"
      autocomplete="off"
      aria-label={t("names-tag-of", { row: label })}
      aria-invalid={bad}
      aria-describedby={describedby}
      oninput={(e) => setLang({ type: "Tag", value: e.currentTarget.value })}
    />
    <span class="is">{languageName(lang.value.trim())}</span>
  {/if}
{/if}

<style>
  select {
    max-width: 100%;
  }
  .iri {
    flex: 1 1 300px;
    font-family: var(--font-mono);
  }
  .tag {
    width: 72px;
    font-family: var(--font-mono);
  }
  .bad {
    border-color: var(--error);
  }
  .is {
    color: var(--text-faint);
    font-size: var(--size-list);
  }
</style>
