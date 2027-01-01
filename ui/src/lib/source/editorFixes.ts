import { RangeSet, StateEffect, StateField, type Extension } from "@codemirror/state";
import { EditorView, GutterMarker, type KeyBinding, ViewPlugin, lineNumberMarkers } from "@codemirror/view";
import type { Place } from "../actions/context";
import { actionTip } from "../actions/menus";
import { quickFixes } from "../actions/edit";
import { problemMenu } from "../actions/problem";
import { untilGoingOn } from "../async/goingon.svelte";
import { Requests } from "../async/requests";
import { t } from "../i18n/i18n.svelte";
import { type Bulb, BulbLookup, bulbClass, bulbSign } from "../problems/bulb";
import { NO_PROBLEMS_HERE, applyFirstFixAt, problemIds, problemsNow, showFixesAt, showFixesOf } from "../problems/quickfix";
import { type OpenMenu, menuAt } from "../shell/ContextMenu.svelte";
import type { Workspace } from "../shell/workspace.svelte";
import { setPart } from "./decorations";

/** CodeMirror owns the keys in a text field. The Edit menu uses the same actions at the caret. A light bulb in the
 *  place of the line number shows where the line of the caret has a fix. A right click on a mark opens the menu of its
 *  problems. */
export function editorFixes(
  workspace: () => Workspace,
  editor: () => EditorView | null,
  pin: (element: HTMLElement, ids: string[], bulb?: HTMLElement) => void,
  openMenu: (menu: OpenMenu) => void,
) {
  /** The marks that touch `from` to `to`. */
  function marksIn(view: EditorView, from: number, to: number): HTMLElement[] {
    return [...view.dom.querySelectorAll<HTMLElement>("[data-problems]")].filter((m) => {
      const start = view.posAtDOM(m, 0);
      return start <= to && from <= start + (m.textContent?.length ?? 0);
    });
  }

  function atCaret(): HTMLElement[] {
    const view = editor();
    if (!view) return [];
    const { head } = view.state.selection.main;
    return marksIn(view, head, head);
  }

  /** The marks of the line of the caret, those at the caret first. */
  function marked(): HTMLElement[] {
    const view = editor();
    if (!view) return [];
    const line = view.state.doc.lineAt(view.state.selection.main.head);
    return [...new Set([...atCaret(), ...marksIn(view, line.from, line.to)])];
  }

  const show = () => showFixesAt(marked(), pin);

  const place: Place = {
    quickFixes: {
      enabled: () => (problemIds(marked()).length > 0 ? true : NO_PROBLEMS_HERE),
      show,
      // Elsewhere in the line the user sees first what a fix is for.
      applyFirst: () => (atCaret().length > 0 ? void applyFirstFixAt(workspace(), atCaret, pin, marked) : show()),
    },
  };
  const keys: KeyBinding[] = [
    { key: "Alt-Enter", run: () => (place.quickFixes?.show(), true) },
    { key: "Alt-Shift-Enter", run: () => (place.quickFixes?.applyFirst(), true) },
  ];

  class BulbMarker extends GutterMarker {
    constructor(readonly bulb: Bulb) {
      super();
    }

    override eq(other: BulbMarker) {
      return other.bulb.error === this.bulb.error && other.bulb.ids.join(" ") === this.bulb.ids.join(" ");
    }

    override toDOM(view: EditorView) {
      const dom = document.createElement("span");
      dom.className = bulbClass(this.bulb.error);
      dom.title = actionTip(quickFixes);
      dom.innerHTML = bulbSign(this.bulb.error);
      // The caret stays where it is.
      dom.addEventListener("mousedown", (event) => event.preventDefault());
      dom.addEventListener("click", () => {
        view.focus();
        void showFixesOf(workspace(), this.bulb.ids, marked, (element) => pin(element, this.bulb.ids, dom));
      });
      return dom;
    }
  }

  const setBulb = StateEffect.define<Bulb | null>();
  const bulbField = StateField.define<{ line: number; bulb: Bulb } | null>({
    create: () => null,
    update(value, tr) {
      const line = tr.state.doc.lineAt(tr.state.selection.main.head).from;
      for (const effect of tr.effects) if (effect.is(setBulb)) return effect.value && { line, bulb: effect.value };
      return tr.docChanged || value?.line !== line ? null : value;
    },
    provide: (field) =>
      lineNumberMarkers.from(field, (value) => (value ? RangeSet.of([new BulbMarker(value.bulb).range(value.line)]) : RangeSet.empty)),
  });
  const lookups = ViewPlugin.define((view) => {
    const lookup = new BulbLookup((bulb) => view.dispatch({ effects: setBulb.of(bulb) }));
    return {
      update(update) {
        const drawn = update.transactions.some((tr) => tr.effects.some((effect) => effect.is(setPart)));
        if (update.docChanged || update.selectionSet || drawn) lookup.look(() => problemIds(marked()));
      },
      destroy: () => lookup.end(),
    };
  });

  const menus = ViewPlugin.define(
    () => {
      const requests = new Requests();
      return {
        /** The menu of the marked range at `event`; one asked for later wins. */
        open(event: MouseEvent): boolean {
          const mark = (event.target as HTMLElement | null)?.closest<HTMLElement>("[data-problems]");
          const ids = problemIds(mark ? [mark] : []);
          if (!mark || ids.length === 0) return false;
          event.preventDefault();
          const at = menuAt({ x: event.clientX, y: event.clientY }, mark);
          const ws = workspace();
          void untilGoingOn(async (ticket) => {
            const found = await problemsNow(ws, ids);
            if (found && found.length > 0 && ticket.current) openMenu({ entries: problemMenu(ws, found, true), ...at, label: t("menu-problems") });
          }, requests);
          return true;
        },
        // The text at the pointer is another by then.
        update(update) {
          if (update.docChanged) requests.drop();
        },
        moved: () => requests.drop(),
        destroy: () => requests.end(),
      };
    },
    { eventHandlers: { contextmenu(event) { return this.open(event); }, wheel() { this.moved(); } } },
  );
  const problems: Extension = [bulbField, lookups, menus];
  return { place, keys, problems };
}
