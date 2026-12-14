// The problems of a view tab: marks along the scroll bar, F2 from one to the next, a place shown with its popup.

import { tick } from "svelte";
import { commands, type Anchor, type ViewProblem } from "../api/bindings";
import { call } from "../api/core";
import type { popupContext } from "../popup/side.svelte";
import { locateInView } from "../problems/locate";
import { anchorKey as problemKey, nextProblem } from "../problems/navigate";
import { runFix } from "../problems/quickfix";
import { stripeMarks } from "../problems/stripe";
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
    const { list, view, items } = this.s;
    if (!list || !view) return;
    const keys = new Map(items.map((it, i) => [it.key, i] as const));
    const header = (place: ReturnType<typeof locateInView>): number | null => {
      if (place === null) return null;
      const own = keys.get(place.key);
      if (own !== undefined) return own;
      const folded = [place.group, place.section].find((id) => id !== null && (keys.get(`g:${id}`) ?? keys.get(`s:${id}`)) !== undefined);
      if (folded === undefined || folded === null) return null;
      return keys.get(`g:${folded}`) ?? keys.get(`s:${folded}`) ?? null;
    };
    this.stripe = stripeMarks(
      this.s.problems.counted,
      (p) => header(locateInView(view, p.anchor)),
      (i) => list.offset(i),
      list.totalHeight(),
      Math.max(1, this.s.listHeight),
    );
  };

  /** The item of the problem, if it is in the list. */
  private itemOf(problem: { anchor: Anchor }, keys: Map<string, number>): number | null {
    if (!this.s.view) return null;
    const place = locateInView(this.s.view, problem.anchor);
    return place === null ? null : (keys.get(place.key) ?? null);
  }

  /** The item index of the place of `anchor`, with the folds that hide it opened; -1 if it is not in the view. */
  private async reveal(anchor: Anchor): Promise<number> {
    const s = this.s;
    if (!s.view) return -1;
    const place = locateInView(s.view, anchor);
    if (place === null) return -1;
    let opened = false;
    for (const id of [place.section, place.group]) if (id !== null && s.current.folding.collapsed.delete(id)) opened = true;
    if (opened) {
      touch(s.current.folding);
      s.foldVersion++;
      await tick();
    }
    const index = s.items.findIndex((it) => it.key === place.key);
    // The axiom filter hides the row: the filter goes, a place asked for is never swallowed.
    if (index < 0 && s.shownView !== s.view && filters(s.ws.axiomsScope(s.current.id))) {
      s.ws.setTabScope(s.current.id, everything());
      await tick();
      return s.items.findIndex((it) => it.key === place.key);
    }
    return index;
  }

  /** Scrolls the row a third from the top, focuses it and pins the popup of its problems. */
  readonly show = async (problem: ViewProblem, position: { n: number; of: number } | null) => {
    const s = this.s;
    const index = await this.reveal(problem.anchor);
    if (index < 0 || !s.list) return;
    await s.focusAt(index);
    const element = s.list.element();
    if (element) s.list.scrollTo(Math.max(0, s.list.offset(index) - element.clientHeight / 3));
    await tick();
    const cell = s.list.element()?.querySelector<HTMLElement>(`[data-focus="${CSS.escape(s.items[index].key)}"]`);
    const marked = [...(cell?.querySelectorAll<HTMLElement>("[data-problems]") ?? [])];
    const at = marked.find((m) => m.dataset.problems?.split(" ").includes(problem.id)) ?? marked[0];
    if (at) this.popups.pin(at, null, position);
  };

  /** A place asked for from elsewhere (a Navigate fix, the Problems window), once this tab shows its view. */
  readonly revealPending = () => {
    const s = this.s;
    const wanted = s.ws.pendingReveal;
    if (!wanted || !s.view || s.shown !== s.current.key) return;
    const target = s.target;
    const mine =
      wanted.view.type === "Entity" ? target.type === "entity" && target.iri === wanted.view.iri : target.type === "ontology" && target.doc === wanted.view.doc;
    if (!mine) return;
    s.ws.pendingReveal = null;
    if (wanted.anchor) void this.show({ id: wanted.ids[0] ?? "", rule: "", severity: "Error", anchor: wanted.anchor, counted: true }, null);
  };

  /** The places of a rejected command are marked until the model changes or Esc. */
  readonly markRejected = () => {
    this.s.problems.setTransient(
      this.s.ws.rejected.flatMap((d) =>
        d.locations.flatMap((l) => (l.anchor ? [{ id: d.id, rule: d.rule, severity: "Error" as const, anchor: l.anchor, counted: false }] : [])),
      ),
    );
  };

  /** F2 / Shift+F2: the next or previous counted problem, wrapping. */
  readonly step = async (forward: boolean) => {
    const s = this.s;
    const all = s.problems.all;
    const counted = s.problems.counted;
    if (counted.length === 0) return;
    const items = s.items;
    const keys = new Map(items.map((it, i) => [it.key, i] as const));
    const at = items.findIndex((it) => it.key === s.current.focus);
    // `from`: an index into `all`; the row in focus decides, else the top of the view.
    let from: number | null = null;
    if (at >= 0) {
      const positions = all.map((p, i) => ({ i, item: this.itemOf(p, keys) })).filter((x) => x.item !== null && all[x.i].counted);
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
    const n = counted.indexOf(next) + 1;
    await this.show(next, { n, of: counted.length });
  };

  /** Shows the counted problem `id`. */
  readonly jumpTo = async (id: string) => {
    const problem = this.s.problems.counted.find((p) => p.id === id);
    if (problem) await this.show(problem, null);
  };

  /** Shows the counted problem at the place `key`. */
  readonly jumpToKey = async (key: string) => {
    const problem = this.s.problems.counted.find((p) => problemKey(p.anchor) === key);
    if (problem) await this.show(problem, null);
  };

  /** Alt+Enter: the popup of all problems of the row in focus, pinned; Alt+Shift+Enter (`first`) applies the first fix
   *  of the first; without one a note. */
  readonly here = (first: boolean) => {
    const s = this.s;
    const cell = s.list?.element()?.querySelector<HTMLElement>(`[data-focus="${CSS.escape(s.current.focus ?? "")}"]`);
    const marked = [...(cell?.querySelectorAll<HTMLElement>("[data-problems]") ?? [])];
    const ids = [...new Set(marked.flatMap((m) => m.dataset.problems?.split(" ") ?? []))];
    if (ids.length === 0) {
      s.ws.notify({ kind: "info", text: "No Problems Here" });
      return;
    }
    if (!first) {
      this.popups.pin(marked[0], ids, null);
      return;
    }
    void call(commands.diagnosticsById([ids[0]]))
      .then((found) => {
        if (found[0]) void runFix(s.ws, found[0], 0);
      })
      .catch((err) => s.ws.report(err));
  };
}
