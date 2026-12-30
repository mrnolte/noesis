// The problems of a view tab: marks along the scroll bar, F2 from one to the next, a place shown with its popup.

import { tick } from "svelte";
import type { Message, ViewProblem } from "../api/bindings";
import { MODIFIERS } from "../actions/action";
import type { popupContext } from "../popup/side.svelte";
import { locateInView } from "../problems/locate";
import { anchorKey as problemKey, nextProblem, walked } from "../problems/navigate";
import { NO_PROBLEMS_HERE, PROBLEM_GONE, applyFirstFixAt, problemIds, showFixesAt, showFixesOf } from "../problems/quickfix";
import { stripeKey, stripeMarks } from "../problems/stripe";
import type { Ticket } from "../async/requests";
import type { RailMark } from "../scroll/overlay";
import { everything, filters } from "../shell/scope";
import { touch } from "./flatten";
import type { ViewState } from "./state.svelte";

export class ProblemNav {
  /** The marks along the scroll bar, from the height index after the list has settled. */
  stripe = $state.raw<RailMark[]>([]);

  constructor(
    private readonly s: ViewState,
    private readonly popups: ReturnType<typeof popupContext>,
  ) {}

  /** The marks along the scroll bar for the items and problems now: a part folded away shows at its header's place. */
  readonly mark = () => {
    const { list, view } = this.s;
    if (!list || !view) return;
    const at = (key: string) => this.at(key) ?? undefined;
    const header = (place: ReturnType<typeof locateInView>): number | null => {
      if (place === null) return null;
      const own = at(place.key);
      if (own !== undefined) return own;
      for (const parent of place.parents?.toReversed() ?? []) {
        const index = at(parent);
        if (index !== undefined) return index;
      }
      const folded = [place.group, place.section].find((id) => id !== null && (at(`g:${id}`) ?? at(`s:${id}`)) !== undefined);
      if (folded === undefined || folded === null) return null;
      return at(`g:${folded}`) ?? at(`s:${folded}`) ?? null;
    };
    this.stripe = stripeMarks(
      this.s.problems.counted,
      (p) => header(locateInView(view, p.anchor, p.value_type_path)),
      (i) => list.offset(i),
      list.totalHeight(),
      Math.max(1, this.s.listHeight),
    );
  };

  /** The place of the item `key` in the list, if it is there. */
  private at(key: string): number | null {
    const i = this.s.indexOf(key);
    return i < 0 ? null : i;
  }

  /** The item of the problem, if it is in the list. */
  private itemOf(problem: ViewProblem): number | null {
    if (!this.s.view) return null;
    const place = locateInView(this.s.view, problem.anchor, problem.value_type_path);
    return place === null ? null : this.at(place.key);
  }

  /** The item index of the place of `problem`, with the folds that hide it opened; -1 if it is not in the view. */
  private async reveal(problem: ViewProblem, jump: Ticket): Promise<number> {
    const s = this.s;
    if (problem.anchor.type === "Row" && problem.value_type_path?.length && !(await s.loadForJump(problem.anchor.axiom))) return -1;
    if (!jump.current || !s.view) return -1;
    const place = locateInView(s.view, problem.anchor, problem.value_type_path);
    if (place === null) return -1;
    let opened = false;
    for (const id of [place.section, place.group]) if (id !== null && s.current.folding.collapsed.delete(id)) opened = true;
    for (const parent of place.parents ?? []) {
      if (!s.current.folding.expanded.has(parent)) {
        s.current.folding.expanded.add(parent);
        opened = true;
      }
    }
    if (opened) {
      touch(s.current.folding);
      s.foldVersion++;
      await tick();
      if (!jump.current) return -1;
    }
    const index = s.indexOf(place.key);
    // The axiom filter hides the row: the filter goes, a place asked for is never swallowed.
    if (index < 0 && s.shownView !== s.view && filters(s.ws.axiomsScope(s.current.id))) {
      s.ws.setTabScope(s.current.id, everything());
      await tick();
      return s.indexOf(place.key);
    }
    return index;
  }

  /** Scrolls the row a third from the top, focuses it and pins the popup of its problems. A click or key meanwhile,
   *  anywhere in the window, ends the jump: it must not take the focus from where the user went on. */
  readonly show = async (problem: ViewProblem, position: { n: number; of: number } | null) => {
    const { jumps } = this.s;
    const jump = jumps.next();
    const onpointerdown = () => jumps.drop();
    const onkeydown = (event: KeyboardEvent) => {
      if (!MODIFIERS.has(event.key)) jumps.drop();
    };
    window.addEventListener("pointerdown", onpointerdown, true);
    window.addEventListener("keydown", onkeydown, true);
    try {
      await this.go(problem, position, jump);
    } finally {
      window.removeEventListener("pointerdown", onpointerdown, true);
      window.removeEventListener("keydown", onkeydown, true);
    }
  };

  private async go(problem: ViewProblem, position: { n: number; of: number } | null, jump: Ticket) {
    const s = this.s;
    if ((await this.reveal(problem, jump)) < 0 || !jump.current) return;
    // The view can change at each step: the row is where its place is then.
    let index = this.itemOf(problem);
    if (index === null || !s.list) return;
    await s.focusAt(index, jump);
    if (!jump.current) return;
    index = this.itemOf(problem);
    if (index === null || !s.list) return this.s.ws.notify({ kind: "info", text: PROBLEM_GONE });
    const { key } = s.items[index];
    if (s.current.focus !== key) await s.focusAt(index, jump);
    if (!jump.current || !s.list) return;
    const element = s.list.element();
    if (element) s.list.scrollTo(Math.max(0, s.list.offset(index) - element.clientHeight / 3));
    await tick();
    if (!jump.current) return;
    const cell = s.list?.element()?.querySelector<HTMLElement>(`[data-focus="${CSS.escape(key)}"]`);
    const marked = [...(cell?.querySelectorAll<HTMLElement>("[data-problems]") ?? [])];
    const at = marked.find((m) => m.dataset.problems?.split(" ").includes(problem.id));
    if (at) this.popups.pin(at, null, position);
  }

  /** A place asked for from elsewhere (a Navigate fix, the Problems window), once this tab shows its view. */
  readonly revealPending = () => {
    const s = this.s;
    const wanted = s.ws.pendingReveal;
    // A place in the source text is the source editor's to show.
    if (!wanted || wanted.text || wanted.tab !== s.current.id || !s.view || s.shown !== s.current.key) return;
    const target = s.target;
    const mine =
      wanted.view.type === "Entity" ? target.type === "entity" && target.iri === wanted.view.iri : target.type === "ontology" && target.doc === wanted.view.doc;
    if (!mine) return;
    s.ws.pendingReveal = null;
    const { anchor } = wanted;
    if (anchor) {
      const id = wanted.ids[0] ?? "";
      const problem = s.problems.all.find((p) => p.id === id && problemKey(p.anchor) === problemKey(anchor));
      void this.show(problem ?? { id, rule: "", severity: "Error", anchor, value_type_path: null, counted: true }, null);
    }
  };

  /** The places of a rejected command are marked until the model changes or Esc. */
  readonly markRejected = () => {
    this.s.problems.setTransient(
      this.s.ws.rejected.flatMap((d) =>
        d.locations.flatMap((l) => (l.anchor ? [{ id: d.id, rule: d.rule, severity: "Error" as const, anchor: l.anchor, value_type_path: null, counted: false }] : [])),
      ),
    );
  };

  /** F2 / Shift+F2: the next or previous counted problem, wrapping. */
  readonly step = async (forward: boolean) => {
    const s = this.s;
    const all = s.problems.all;
    const stops = all.filter(walked);
    if (stops.length === 0) return;
    s.ws.dropPlaces();
    const at = s.indexOf(s.current.focus);
    // `from`: an index into `all`; the row in focus decides, else the top of the view.
    let from: number | null = null;
    if (at >= 0) {
      const positions = all.map((p, i) => ({ i, item: this.itemOf(p) })).filter((x) => x.item !== null && walked(all[x.i]));
      const same = positions.filter((x) => x.item === at);
      if (same.length > 0) from = forward ? same[same.length - 1].i : same[0].i;
      else {
        const before = positions.filter((x) => (x.item as number) < at);
        const after = positions.filter((x) => (x.item as number) > at);
        from = forward ? (before.at(-1)?.i ?? null) : (after[0]?.i ?? null);
      }
    }
    const next = nextProblem(all, from, forward);
    if (!next) return;
    const n = stops.indexOf(next) + 1;
    await this.show(next, { n, of: stops.length });
  };

  /** Shows the counted problem `id`. */
  readonly jumpTo = async (id: string) => {
    const problem = this.s.problems.counted.find((p) => p.id === id);
    if (problem) await this.show(problem, null);
  };

  /** Shows the counted problem at the place `key`. */
  readonly jumpToKey = async (key: string) => {
    const problem = this.s.problems.counted.find((p) => stripeKey(p) === key);
    if (problem) await this.show(problem, null);
  };

  /** The marks of problems in the item in focus; none without a focus or in the source. */
  private marksHere(): HTMLElement[] {
    const s = this.s;
    if (s.current.mode === "source" || s.current.focus === null) return [];
    const cell = s.list?.element()?.querySelector<HTMLElement>(`[data-focus="${CSS.escape(s.current.focus)}"]`);
    return [...(cell?.querySelectorAll<HTMLElement>("[data-problems]") ?? [])];
  }

  /** Whether the item in focus has problems; else why not. */
  readonly problemsHere = (): true | Message => (problemIds(this.marksHere()).length > 0 ? true : NO_PROBLEMS_HERE);

  /** Alt+Enter: the problems of the item in focus with their fixes, pinned. */
  readonly showFixesHere = () => showFixesAt(this.marksHere(), (element, ids) => this.popups.pin(element, ids, null));

  /** The ids of the problems the item in focus shows. */
  readonly idsHere = () => problemIds(this.marksHere());

  /** The light bulb of the item in focus: the problems `ids` it stood for with their fixes, pinned. */
  readonly showFixesOf = (ids: string[]) => void showFixesOf(this.s.ws, ids, () => this.marksHere(), (element) => this.popups.pin(element, ids, null));

  /** Alt+Shift+Enter: apply a single fix or show the choices for the focused item. */
  readonly applyFirstFixHere = () => void applyFirstFixAt(this.s.ws, () => this.marksHere(), (element, ids) => this.popups.pin(element, ids, null));
}
