<!-- Inline text editing with stable display geometry. Enter/blur commits; Escape cancels. Whoever closes the field, saves or closes the window, what was typed goes to what the field was opened for; refused once the field is gone, the tab tells it. External changes stay visible as a hint without replacing the draft. Unchanged Ctrl/Cmd+click follows the underlying reference. -->
<script lang="ts">
  import { composing } from "../shell/keys";
  import { tick, untrack, type Snippet } from "svelte";
  import type { FieldError } from "../api/bindings";
  import { icons } from "../icons";
  import type { SourceInput } from "../shell/session.svelte";
  import { tab, type FieldText } from "../view/context";
  import { follow } from "../view/stops";
  import { t, worded } from "../i18n/i18n.svelte";

  let {
    editing = $bindable(false),
    text,
    editable,
    mono = false,
    markdown = false,
    multiline = false,
    label,
    placeholder = "",
    onopen,
    oncancel,
    display,
    outside = false,
    elsewhere = false,
    problem = null,
    wide = false,
    tools,
    toolsWidth = 0,
    fresh = false,
  }: {
    editing?: boolean;
    text: string;
    editable: boolean;
    mono?: boolean;
    markdown?: boolean;
    multiline?: boolean;
    label: string;
    placeholder?: string;
    /** The field opens: what its text is for from now on, whatever the row around it shows later. */
    onopen: () => FieldText;
    oncancel?: () => void;
    display?: Snippet;
    outside?: boolean;
    /** What the field was opened for changed elsewhere or is gone. */
    elsewhere?: boolean;
    /** An error to show from the start of editing (a change elsewhere in the row needs another text); Enter commits
     *  even an unchanged text then. */
    problem?: FieldError | null;
    /** As wide as its column, not as its text. */
    wide?: boolean;
    /** Buttons at the right end inside the field. */
    tools?: Snippet;
    /** The room they take, in px. */
    toolsWidth?: number;
    /** A field of a new row: Enter commits even the text it started with (an empty value). */
    fresh?: boolean;
  } = $props();

  let box: HTMLSpanElement | undefined = $state();
  let ghost: HTMLSpanElement | undefined = $state();
  let start = $state("");
  let error: FieldError | null = $state(null);
  const ctx = tab();
  const id = $props.id();
  /** One editing of the field, from its opening until its last answer, which can come after it closed. */
  interface Session {
    of: FieldText;
    label: string;
    /** The element with the text; `null` once the field closed. */
    box: HTMLElement | null;
    /** The text when the field closed. */
    typed: string;
    /** The commit under way. */
    busy: Promise<void> | null;
    /** The text was typed on while the commit was under way, and the field left: it goes out after that. */
    again: boolean;
    /** The text the core refused, and why. */
    refused: { text: string; error: FieldError } | null;
    /** Nothing is left to do: taken, unchanged, given up with Escape, or told. */
    done: boolean;
    input: SourceInput | null;
  }
  let session: Session | null = null;
  /** The core took a commit, whose text the owner has not brought yet: the next one is no change from elsewhere. */
  let awaited = $state(false);
  /** Where the click that started editing was, for the caret. */
  let clickAt: { x: number; y: number } | null = null;

  const textOf = (node: HTMLElement): string => node.textContent ?? "";
  // The text the core had when editing started; a newer one means the row changed elsewhere.
  const changedElsewhere = $derived(editing && !awaited && (text !== start || elsewhere));

  /** What keeps the text from being taken as it is, or happened to it. */
  const trouble = $derived.by(() => {
    if (error) return worded(error.message);
    if (outside) return t("field-changed-disk");
    return changedElsewhere ? t("field-changed") : null;
  });

  // The binding can tell of the same state again.
  const open = $derived(editing);
  $effect(() => {
    if (!open || !box) return;
    const held = box;
    const mine = untrack(() => started(held));
    return () => closed(mine);
  });

  function started(held: HTMLElement): Session {
    const mine: Session = { of: onopen(), label, box: held, typed: "", busy: null, again: false, refused: null, done: false, input: null };
    session = mine;
    awaited = false;
    start = text;
    held.textContent = text;
    error = problem;
    hold(mine);
    held.focus();
    const at = clickAt;
    clickAt = null;
    const selection = window.getSelection();
    if (!(at && caretAt(held, at.x, at.y)) && selection && held.firstChild) {
      const range = document.createRange();
      range.selectNodeContents(held);
      range.collapse(false);
      selection.removeAllRanges();
      selection.addRange(range);
    }
    return mine;
  }

  /** The field of `mine` closed, by itself or because its owner, another field or the tab closed it: a text that did
   *  not go out yet goes now, and one refused is told, as no field shows it any more. */
  function closed(mine: Session) {
    if (mine.box === null) return;
    const changed = dirty(mine);
    mine.typed = textOf(mine.box);
    mine.box = null;
    if (session === mine) session = null;
    if (mine.done) over(mine);
    // The commit under way goes on with the text.
    else if (mine.busy !== null) return;
    else if (!changed) over(mine);
    else if (mine.of.part) {
      over(mine);
      if (mine.typed.trim() !== "") mine.of.dropped?.(mine.typed);
    }
    else if (mine.refused?.text === mine.typed) tell(mine, mine.refused.error);
    else run(mine, rest(mine, null));
  }

  /** The text typed into the closed field of `mine` after `sent` went out goes out too. */
  async function rest(mine: Session, sent: string | null) {
    if (mine.done) return;
    if (mine.typed !== sent) {
      const result = await mine.of.commit(mine.typed, () => false);
      mine.refused = result === null ? null : { text: mine.typed, error: result };
    }
    if (mine.done) return;
    if (mine.refused !== null) tell(mine, mine.refused.error);
    else over(mine);
  }

  function tell(mine: Session, why: FieldError) {
    over(mine);
    ctx?.refused(mine.label, mine.typed, why);
  }

  function over(mine: Session) {
    mine.done = true;
    if (mine.input) ctx?.ws.session.inputs.delete(mine.input);
    mine.input = null;
  }

  function run(mine: Session, work: Promise<void>) {
    mine.busy = work.finally(() => {
      mine.busy = null;
      if (mine.again && session === mine) commit();
      mine.again = false;
    });
  }

  /** Whether the open field of `mine` holds a text that is not the one it started with. */
  const dirty = (mine: Session): boolean => mine.box !== null && textOf(mine.box) !== untrack(() => start);

  /** Saving and closing know of what is typed and not in the model: they send it first. */
  function hold(mine: Session) {
    const { doc } = mine.of;
    if (!ctx || doc === null) return;
    let mark = {};
    let marked: string | null = null;
    /** The core does not have the text, and sending it again does not help. */
    const untaken = () => {
      if (mine.done || mine.box === null) return false;
      return dirty(mine) ? mine.of.part === true || mine.refused?.text === textOf(mine.box) : mine.of.begun === true;
    };
    mine.input = {
      doc,
      // It is at no version of a source text.
      base: 0,
      get inputMark() {
        const now = mine.box ? textOf(mine.box) : mine.typed;
        if (now !== marked) mark = {};
        marked = now;
        return mark;
      },
      holdsUntaken: () => mine.busy === null && untaken(),
      hasPending: () => mine.busy !== null || (!mine.done && dirty(mine) && !untaken()),
      drained: () => mine.busy === null && (mine.done || !dirty(mine)),
      async settle(retry = true) {
        let again = retry;
        while (!mine.done) {
          if (mine.busy !== null) {
            await mine.busy;
            continue;
          }
          if (mine.box === null || !dirty(mine) || mine.of.part) return;
          if (mine.refused?.text === textOf(mine.box)) {
            if (!again) return;
            again = false;
          }
          commit();
        }
      },
      end: () => {
        mine.done = true;
      },
    };
    ctx.ws.session.inputs.add(mine.input);
  }

  $effect(() => {
    const now = text;
    untrack(() => {
      if (!awaited) return;
      awaited = false;
      start = now;
    });
  });

  function begin(event: MouseEvent) {
    // Ctrl/Cmd+click follows a reference instead.
    if (!editable || editing || event.ctrlKey || event.metaKey) return;
    clickAt = { x: event.clientX, y: event.clientY };
    editing = true;
  }

  /** Puts the caret into `box` at the point `x`, `y`; false if the point is not on its text. The text lies where the
   *  display lay, so this is where the click was. */
  function caretAt(box: HTMLElement, x: number, y: number): boolean {
    const doc = box.ownerDocument as Document & {
      caretPositionFromPoint?: (x: number, y: number) => { offsetNode: Node; offset: number } | null;
      caretRangeFromPoint?: (x: number, y: number) => Range | null;
    };
    let node: Node | null = null;
    let offset = 0;
    if (typeof doc.caretPositionFromPoint === "function") {
      const position = doc.caretPositionFromPoint(x, y);
      node = position?.offsetNode ?? null;
      offset = position?.offset ?? 0;
    } else if (typeof doc.caretRangeFromPoint === "function") {
      const range = doc.caretRangeFromPoint(x, y);
      node = range?.startContainer ?? null;
      offset = range?.startOffset ?? 0;
    }
    const selection = window.getSelection();
    if (!node || !selection || !box.contains(node)) return false;
    const range = doc.createRange();
    range.setStart(node, offset);
    range.collapse(true);
    selection.removeAllRanges();
    selection.addRange(range);
    return true;
  }

  /** Ctrl/Cmd+click while editing: the reference of the display at the pointer, if the text is still as shown. */
  function followHere(event: MouseEvent) {
    if (!(event.ctrlKey || event.metaKey) || !ghost || !box || (box.textContent ?? "") !== start) return;
    const hit = [...ghost.querySelectorAll<HTMLElement>("[data-ref],[data-doc],[data-href]")].find((element) =>
      [...element.getClientRects()].some(
        (r) => event.clientX >= r.left && event.clientX <= r.right && event.clientY >= r.top && event.clientY <= r.bottom,
      ),
    );
    if (!hit) return;
    event.preventDefault();
    follow(hit, event);
  }

  /** Sends the text of the open field, unless an earlier one waits for its answer: then it goes out after that. */
  function commit() {
    const mine = session;
    if (mine === null || mine.busy !== null || mine.box === null) return;
    const draft = textOf(mine.box);
    if (draft === start && !changedElsewhere && problem === null && !fresh) {
      mine.done = true;
      editing = false;
      return;
    }
    run(mine, send(mine, draft));
  }

  async function send(mine: Session, draft: string) {
    const moved = () => mine.box !== null && textOf(mine.box) !== draft;
    const result = await mine.of.commit(draft, moved);
    mine.refused = result === null ? null : { text: draft, error: result };
    if (mine.box === null) {
      await rest(mine, draft);
      return;
    }
    if (moved()) {
      // The answer is about another text: the field keeps the newer one, without the error of the older.
      error = null;
      // What was taken is what the field starts from now, also before the owner brings it.
      if (result === null) {
        awaited = text === start;
        start = awaited ? draft : text;
      }
      mine.again = mine.box !== document.activeElement;
      return;
    }
    error = result;
    if (result === null) {
      mine.done = true;
      editing = false;
      return;
    }
    await tick();
    mine.box?.focus();
  }

  /** The error goes: what it was about changed (another value type). */
  export function clearError() {
    error = null;
    if (session) session.refused = null;
  }

  function cancel() {
    if (session) session.done = true;
    error = null;
    editing = false;
    oncancel?.();
  }

  /** Only what ends the editing stays here: the keys of the app work as in every text field (`inText`). */
  function onkeydown(event: KeyboardEvent) {
    if (composing(event)) {
      event.stopPropagation();
    } else if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      cancel();
    } else if (event.key === "Enter") {
      event.stopPropagation();
      if (event.shiftKey && (markdown || multiline)) return;
      event.preventDefault();
      commit();
    }
  }

  function onblur() {
    if (!session || session.done || !editing) return;
    // Leaving a field of a new row as it started ends editing only.
    if (fresh && (box?.textContent ?? "") === start && problem === null) {
      editing = false;
      return;
    }
    commit();
  }

  /** Wraps the selection in `mark` (the Markdown bar). */
  function wrap(mark: string) {
    if (!box) return;
    const selection = window.getSelection();
    const content = box.textContent ?? "";
    let from = content.length;
    let to = content.length;
    if (selection && selection.rangeCount > 0) {
      const range = selection.getRangeAt(0);
      if (box.contains(range.startContainer)) {
        const before = document.createRange();
        before.selectNodeContents(box);
        before.setEnd(range.startContainer, range.startOffset);
        from = before.toString().length;
        to = from + range.toString().length;
      }
    }
    box.textContent = content.slice(0, from) + mark + content.slice(from, to) + mark + content.slice(to);
    box.focus();
  }
</script>

<span class="fbw" class:block={multiline || markdown || wide} style:--tools="{toolsWidth}px">
  {#if editing}
    {#if markdown}
      <span class="ovl mdbar" role="toolbar" aria-label={t("field-formatting")}>
        <button type="button" class="ib sm" title={t("field-bold")} aria-label={t("field-bold")} onmousedown={(e) => e.preventDefault()} onclick={() => wrap("**")}>{@html icons.textBold}</button>
        <button type="button" class="ib sm" title={t("field-italic")} aria-label={t("field-italic")} onmousedown={(e) => e.preventDefault()} onclick={() => wrap("*")}>{@html icons.textItalic}</button>
        <button type="button" class="ib sm" title={t("field-code")} aria-label={t("field-code")} onmousedown={(e) => e.preventDefault()} onclick={() => wrap("`")}>{@html icons.code}</button>
        <span class="mdl">Markdown</span>
      </span>
    {/if}
    <span
      bind:this={box}
      class="fb ed"
      class:mono
      class:err={error !== null}
      contenteditable="plaintext-only"
      role="textbox"
      tabindex="0"
      aria-label={label}
      aria-multiline={multiline || markdown}
      aria-invalid={error !== null}
      aria-describedby="{id}-hint"
      data-placeholder={placeholder}
      {onkeydown}
      {onblur}
      onclick={followHere}
    ></span>
    {#if display && !markdown}
      <span bind:this={ghost} class="fb ghost" class:mono aria-hidden="true">{@render display()}</span>
    {/if}
    <span class="ovl edhint" class:bad={trouble !== null} id="{id}-hint">
      {#if trouble !== null}<span role="alert">{trouble}</span>{:else}{markdown || multiline ? t("field-hint-lines") : t("field-hint")}{/if}
    </span>
  {:else}
    <!-- Named by its own label and what it holds; without a word to show it says on hover what it is. -->
    <span
      class="fb"
      id={editable ? id : undefined}
      class:hov={editable}
      class:mono
      class:empty={text === "" && placeholder !== ""}
      onclick={begin}
      role={editable ? "group" : undefined}
      aria-label={editable ? t("field-edit", { what: label }) : undefined}
      aria-labelledby={editable ? `${id} ${id}-text` : undefined}
      title={editable && !/[\p{L}\p{N}]/u.test(text + placeholder) ? t("field-edit", { what: label }) : undefined}
      ><span id={editable ? `${id}-text` : undefined}>{#if display}{@render display()}{:else if text === ""}{placeholder}{:else}{text}{/if}</span></span
    >
  {/if}
  {#if tools}<span class="ftools">{@render tools()}</span>{/if}
</span>

<style>
  .fbw {
    position: relative;
    display: inline-block;
    min-width: 0;
    max-width: 100%;
    vertical-align: top;
  }
  .fbw.block {
    display: block;
  }
  .fb {
    display: block;
    border: 1px solid transparent;
    border-radius: var(--radius-pill);
    padding: 0 6px;
    margin-left: -7px;
    min-height: 22px;
    line-height: var(--row-line);
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
    outline: none;
    max-width: calc(100% + 7px);
    overflow-wrap: anywhere;
    white-space: pre-wrap;
  }
  .fb.mono {
    font-family: var(--font-mono);
    font-size: var(--size-mono);
  }
  /* Room for the buttons inside the field, at its right end. */
  .fbw .fb {
    padding-right: calc(6px + var(--tools));
  }
  .ftools {
    position: absolute;
    top: 0;
    right: var(--iri-tools-right, 0px);
    height: 22px;
    display: flex;
    align-items: center;
    gap: 1px;
    padding-right: 1px;
  }
  .ftools > :global(*) {
    opacity: 0;
    transition: opacity 0.12s;
  }
  .fbw:hover .ftools > :global(*),
  .ftools > :global(:focus-visible),
  .ftools > :global(.keep) {
    opacity: 1;
  }
  .fb.hov {
    cursor: text;
  }
  .fb.hov:hover {
    border-color: var(--border-field);
  }
  .fb.empty {
    color: var(--text-faint);
  }
  .fb.ed {
    border-color: var(--focus);
    box-shadow: 0 0 0 1px var(--focus);
    background: var(--bg-edit);
    min-width: 120px;
  }
  .fb.ghost {
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
    visibility: hidden;
    pointer-events: none;
  }
  .fb.ed:empty::before {
    content: attr(data-placeholder);
    color: var(--text-faint);
  }
  .fb.ed.err {
    border-color: var(--error);
    box-shadow: 0 0 0 1px var(--error);
  }
  .ovl {
    position: absolute;
    z-index: 9;
    font-size: var(--size-badge);
    color: var(--text-soft);
    background: var(--bg-popup);
    border: 1px solid var(--border-popup);
    border-radius: var(--radius-control);
    padding: 2px 7px;
    white-space: nowrap;
    box-shadow: var(--shadow-menu);
    font-style: normal;
    font-family: var(--font-ui);
    font-weight: 400;
  }
  .edhint {
    top: calc(100% + 3px);
    left: -7px;
  }
  .edhint.bad {
    color: var(--error-text);
    white-space: normal;
    max-width: 480px;
  }
  .mdbar {
    bottom: calc(100% + 3px);
    left: -7px;
    display: flex;
    align-items: center;
    gap: 1px;
    padding: 2px;
  }
  .mdl {
    font-size: var(--size-badge);
    color: var(--text-faint);
    padding: 0 6px 0 4px;
  }
</style>
