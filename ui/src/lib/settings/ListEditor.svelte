<!--
  The entries of a list in their order: added, changed, moved with the buttons or Alt and the arrows (which open a
  choice), and removed. What a row holds is up to the caller; one that says nothing yet shows, but is no entry.
-->
<script lang="ts" generics="T">
  import { type Snippet, tick } from "svelte";
  import { t } from "../i18n/i18n.svelte";
  import { icons } from "../icons";
  import { byNumber, composing } from "../shell/keys";
  import Prose from "./Prose.svelte";

  /** What a row needs to show its entry. */
  interface Shown {
    entry: T;
    set: (entry: T) => void;
    /** The place of the row, from 1. */
    place: number;
    /** Whether the entry does not fit; what `describedby` names says why. */
    bad: boolean;
    describedby: string;
  }
  interface Row {
    key: number;
    entry: T;
  }

  let {
    value,
    labelledby,
    describedby,
    disabled = false,
    blank,
    clean,
    named,
    fault = () => null,
    hint = () => null,
    onchange,
    row,
  }: {
    value: T[];
    labelledby: string;
    describedby: string;
    disabled?: boolean;
    /** What a new row holds. */
    blank: () => T;
    /** The entry as the list has it; `null` for a row that says nothing yet. */
    clean: (entry: T) => T | null;
    /** What the buttons of a row call its entry. */
    named: (entry: T) => string;
    /** What does not fit in the entry at the place `at` of `value`. */
    fault?: (at: number) => string | null;
    /** What is worth knowing of the entry `entry`, though it fits. */
    hint?: (entry: T) => string | null;
    onchange: (value: T[]) => void;
    row: Snippet<[Shown]>;
  } = $props();

  const id = $props.id();
  const entriesOf = (rows: Row[]) => rows.map((of) => clean(of.entry)).filter((entry) => entry !== null);

  /** The rows shown last, and a key none has had. */
  let before: Row[] = [];
  let unused = 0;
  /** The rows as they were changed last. They count while they still say what the list holds. */
  let touched = $state.raw<Row[]>([]);
  const rows = $derived.by(() => {
    if (JSON.stringify(entriesOf(touched)) === JSON.stringify(value)) return (before = touched);
    // Changed elsewhere, each entry that is still there keeps its row, so that no button turns to another entry while it
    // has the focus.
    const left = before.map((of) => ({ key: of.key, says: JSON.stringify(clean(of.entry)) }));
    return (before = value.map((entry) => {
      const same = left.findIndex(({ says }) => says === JSON.stringify(entry));
      return { key: same < 0 ? unused++ : left.splice(same, 1)[0].key, entry };
    }));
  });
  /** The place in `value` of each row, for those that are entries. */
  const places = $derived.by(() => {
    let next = 0;
    return rows.map((of) => (clean(of.entry) === null ? null : next++));
  });
  let said = $state("");
  let list: HTMLElement | undefined = $state();

  function put(next: Row[]) {
    touched = next;
    onchange(entriesOf(next));
  }

  const CONTROLS = ":is(input, select, button):not(:disabled)";
  const fieldsAt = (at: number) => [...(list?.querySelectorAll("li")[at]?.querySelectorAll<HTMLElement>(`.entry ${CONTROLS}`) ?? [])];
  /** The control `field` of the entry at the place `at`, else its first one, else the button that adds one. */
  function focusRow(at: number, field = 0) {
    const fields = fieldsAt(at);
    const target = fields[field] ?? fields[0] ?? list?.querySelectorAll("li")[at]?.querySelector<HTMLElement>(CONTROLS);
    (target ?? list?.parentElement?.querySelector<HTMLElement>(".add"))?.focus();
  }

  // The entry with the focus went elsewhere: the same control of the row now at its place takes it, for a button the
  // first one, never a button that changes the list.
  $effect.pre(() => {
    if (rows === touched) return;
    const active = document.activeElement;
    const at = [...(list?.querySelectorAll("li") ?? [])].findIndex((of) => of.contains(active));
    if (at < 0) return;
    const field = fieldsAt(at).findIndex((of) => of === active);
    void tick().then(() => {
      if (document.activeElement === null || document.activeElement === document.body) focusRow(Math.min(at, rows.length - 1), Math.max(0, field));
    });
  });

  async function add() {
    put([...rows, { key: unused++, entry: blank() }]);
    said = "";
    await tick();
    focusRow(rows.length - 1);
  }

  async function remove(at: number) {
    const entry = named(rows[at].entry);
    put(rows.filter((_, other) => other !== at));
    await tick();
    said = t("list-removed", { entry });
    focusRow(Math.min(at, rows.length - 1));
  }

  async function move(at: number, by: 1 | -1) {
    const to = at + by;
    if (to < 0 || to >= rows.length) return;
    const focused = document.activeElement;
    const next = [...rows];
    [next[at], next[to]] = [next[to], next[at]];
    put(next);
    await tick();
    said = t("list-moved", { entry: named(rows[to].entry), at: String(to + 1), count: String(rows.length) });
    // The row went to another place in the document, which takes the focus from it; at an end, one button is off.
    if (!(focused instanceof HTMLElement)) return;
    const off = focused.matches(":disabled");
    (off ? focused.parentElement?.querySelector<HTMLElement>("button:not(:disabled)") : focused)?.focus();
  }

  function onkeydown(event: KeyboardEvent, at: number) {
    if (event.target instanceof HTMLSelectElement) return;
    if (!event.altKey || event.ctrlKey || event.shiftKey || event.metaKey || composing(event) || byNumber(event)) return;
    const by = { ArrowUp: -1, ArrowDown: 1 }[event.key] as 1 | -1 | undefined;
    if (by === undefined) return;
    event.preventDefault();
    event.stopPropagation();
    if (!disabled) void move(at, by);
  }
</script>

<div class="list">
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <ul aria-labelledby={labelledby} aria-describedby={describedby} bind:this={list}>
    {#each rows as of, at (of.key)}
      {@const place = places[at]}
      {@const why = place === null ? null : fault(place)}
      {@const entry = named(of.entry)}
      {@const told = why === null && place !== null ? hint(value[place]) : null}
      <li onkeydown={(event) => onkeydown(event, at)}>
        <div class="row">
          <div class="entry">
            {@render row({
              entry: of.entry,
              set: (entry) => put(rows.map((other) => (other.key === of.key ? { ...other, entry } : other))),
              place: at + 1,
              bad: why !== null,
              describedby: why === null && told === null ? describedby : `${id}-${of.key} ${describedby}`,
            })}
          </div>
          <div class="acts">
            <button type="button" class="ib sm" disabled={disabled || at === 0} aria-label={t("list-up-named", { entry })} title={t("list-up")} onclick={() => void move(at, -1)}>{@html icons.caretUp}</button>
            <button type="button" class="ib sm" disabled={disabled || at === rows.length - 1} aria-label={t("list-down-named", { entry })} title={t("list-down")} onclick={() => void move(at, 1)}>{@html icons.caretDown}</button>
            <button type="button" class="ib sm" {disabled} aria-label={t("list-remove-named", { entry })} title={t("list-remove")} onclick={() => void remove(at)}>{@html icons.trash}</button>
          </div>
        </div>
        {#if why !== null}<div class="bad" id="{id}-{of.key}">{@html icons.warningCircle}<Prose text={why} /></div>{/if}
        {#if told !== null}<div class="told" id="{id}-{of.key}">{told}</div>{/if}
      </li>
    {/each}
  </ul>
  {#if rows.length === 0}<div class="none">{t("list-none")}</div>{/if}
  <button type="button" class="btn add" {disabled} aria-describedby={labelledby} onclick={() => void add()}>{@html icons.plus}{t("list-add")}</button>
  <div class="sr" role="status">{said}</div>
</div>

<style>
  .list {
    position: relative;
    margin: 2px 0 6px;
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    padding: 2px 0;
  }
  .row {
    display: flex;
    align-items: flex-start;
    gap: 6px;
  }
  .entry {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
  }
  .acts {
    flex: none;
    display: flex;
    gap: 2px;
    padding-top: 2px;
  }
  .bad {
    display: flex;
    align-items: baseline;
    gap: 6px;
    margin: 2px 0;
    font-size: var(--size-list);
    color: var(--error-text);
    overflow-wrap: anywhere;
  }
  .told {
    margin: 2px 0;
    font-size: var(--size-list);
    color: var(--text-muted);
  }
  .bad :global(svg) {
    flex: none;
    align-self: center;
    width: 13px;
    height: 13px;
  }
  .none {
    padding: 3px 0;
    font-size: var(--size-list);
    color: var(--text-faint);
  }
  .add {
    margin-top: 4px;
  }
  .add :global(svg) {
    width: 13px;
    height: 13px;
  }
</style>
