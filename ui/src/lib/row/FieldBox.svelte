<!-- Inline text editing with stable display geometry. Enter/blur commits; Escape cancels. A text refused after its field closed is told by the tab. External changes stay visible as a hint without replacing the draft. Unchanged Ctrl/Cmd+click follows the underlying reference. -->
<script lang="ts">
  import { composing } from "../shell/keys";
  import { onDestroy, tick, untrack, type Snippet } from "svelte";
  import type { FieldError } from "../api/bindings";
  import { Requests, type Ticket } from "../async/requests";
  import { icons } from "../icons";
  import { tab } from "../view/context";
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
    oncommit,
    oncancel,
    display,
    outside = false,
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
    /** Commits `text`; `moved` says whether the field holds another text by now, which an owner must not close. */
    oncommit: (text: string, moved: () => boolean) => Promise<FieldError | null>;
    oncancel?: () => void;
    display?: Snippet;
    outside?: boolean;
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
  /** One ticket per editing session: a commit's answer acts only on the session it was made in. */
  const sessions = new Requests();
  interface Session {
    ticket: Ticket;
    /** Ended with Escape: what was typed is given up. */
    cancelled: boolean;
    /** The text at the time the field was left while a commit waited for its answer: it goes out after that. */
    left: string | null;
    /** Why the core refused what the field holds, which shows it. */
    refused: FieldError | null;
  }
  const begun = (): Session => ({ ticket: sessions.next(), cancelled: false, left: null, refused: null });
  let session = begun();
  /** A commit of the current session waits for its answer. */
  let busy = false;
  /** The core took a commit, whose text the owner has not brought yet: the next one is no change from elsewhere. */
  let awaited = $state(false);
  /** Where the click that started editing was, for the caret. */
  let clickAt: { x: number; y: number } | null = null;

  // The text the core had when editing started; a newer one means the row changed elsewhere.
  const changedElsewhere = $derived(editing && !awaited && text !== start);

  $effect(() => {
    if (editing && box && box.dataset.started !== "1") {
      box.dataset.started = "1";
      session = begun();
      busy = false;
      awaited = false;
      start = text;
      box.textContent = text;
      error = problem;
      box.focus();
      const at = clickAt;
      clickAt = null;
      const selection = window.getSelection();
      if (at && caretAt(box, at.x, at.y)) {

      } else if (selection && box.firstChild) {
        const range = document.createRange();
        range.selectNodeContents(box);
        range.collapse(false);
        selection.removeAllRanges();
        selection.addRange(range);
      }
    }
  });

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
  function follow(event: MouseEvent) {
    if (!(event.ctrlKey || event.metaKey) || !ghost || !box || (box.textContent ?? "") !== start) return;
    const hit = [...ghost.querySelectorAll<HTMLElement>("[data-ref],[data-doc],[data-href]")].find((element) =>
      [...element.getClientRects()].some(
        (r) => event.clientX >= r.left && event.clientX <= r.right && event.clientY >= r.top && event.clientY <= r.bottom,
      ),
    );
    if (!hit) return;
    event.preventDefault();
    hit.dispatchEvent(new MouseEvent("click", { bubbles: true, ctrlKey: event.ctrlKey, metaKey: event.metaKey }));
  }

  // The owner closed a field that shows a refusal, as another one was opened: the click on that one may have begun
  // before the refusal came, so nobody read it.
  $effect(() => {
    if (!editing || !box) return;
    const held = box;
    return () => {
      const { cancelled, refused } = session;
      if (!cancelled && refused !== null) ctx?.refused(label, held.textContent ?? "", refused);
    };
  });

  // Editing ended (here or by the owner): a commit still under way no longer acts on the field.
  $effect(() => {
    if (!editing) sessions.drop();
  });
  onDestroy(() => sessions.end());

  /** The field of `ended` closed before the core answered the commit of `text` with `result`: text typed after it goes
   *  out now, and one refused is told, as no field shows it any more. */
  async function answered(ended: Session, text: string, result: FieldError | null, send: typeof oncommit) {
    if (ended.cancelled) return;
    let last = text;
    let refused = result;
    if (ended.left !== null && ended.left !== text) {
      last = ended.left;
      refused = await send(last, () => false);
    }
    if (refused !== null) ctx?.refused(label, last, refused);
  }

  async function commit() {
    if (busy) session.left = box?.textContent ?? null;
    if (busy || !box) return;
    const draft = box.textContent ?? "";
    if (draft === start && !changedElsewhere && problem === null && !fresh) {
      editing = false;
      return;
    }
    const mine = session;
    const { ticket } = mine;
    const send = oncommit;
    const moved = () => ticket.current && (box?.textContent ?? "") !== draft;
    busy = true;
    mine.refused = null;
    // Typed on while the answer was out, and the field left since: that text goes out too.
    let again = false;
    try {
      const result = await send(draft, moved);
      if (!ticket.current) {
        await answered(mine, draft, result, send);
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
        again = box !== document.activeElement;
        return;
      }
      error = result;
      mine.refused = result;
      if (result === null) editing = false;
      else {
        await tick();
        if (ticket.current) box?.focus();
      }
    } finally {
      if (ticket.current) busy = false;
      if (again) void commit();
    }
  }

  /** The error goes: what it was about changed (another value type). */
  export function clearError() {
    error = null;
    session.refused = null;
  }

  function cancel() {
    session.cancelled = true;
    error = null;
    editing = false;
    oncancel?.();
  }

  function onkeydown(event: KeyboardEvent) {
    event.stopPropagation();
    if (composing(event)) return;
    if (event.key === "Escape") {
      event.preventDefault();
      cancel();
    } else if (event.key === "Enter" && !(event.shiftKey && (markdown || multiline))) {
      event.preventDefault();
      void commit();
    }
  }

  function onblur() {
    if (session.cancelled || !editing) return;
    // Leaving a field of a new row as it started ends editing only.
    if (fresh && (box?.textContent ?? "") === start && problem === null) {
      editing = false;
      return;
    }
    void commit();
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
      data-placeholder={placeholder}
      {onkeydown}
      {onblur}
      onclick={follow}
    ></span>
    {#if display && !markdown}
      <span bind:this={ghost} class="fb ghost" class:mono aria-hidden="true">{@render display()}</span>
    {/if}
    <span class="ovl edhint" class:bad={error !== null || changedElsewhere || outside}>
      {#if error}
        {worded(error.message)}
      {:else if outside}
        {t("field-changed-disk")}
      {:else if changedElsewhere}
        {t("field-changed")}
      {:else}
        {markdown || multiline ? t("field-hint-lines") : t("field-hint")}
      {/if}
    </span>
  {:else}
    <span
      class="fb"
      class:hov={editable}
      class:mono
      class:empty={text === "" && placeholder !== ""}
      onclick={begin}
      role={editable ? "button" : undefined}
      aria-label={editable ? t("field-edit", { what: label }) : undefined}
      >{#if display}{@render display()}{:else if text === ""}{placeholder}{:else}{text}{/if}</span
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
    right: 0;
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
