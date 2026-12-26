// Moving rows of a view tab: in the text of the ontology (Move Up/Down, the grip) and to another ontology (the pill).

import { commands, type AxiomIdDto, type Message, type MovePreview, type Row, type TextItemDto } from "../api/bindings";
import { msg, t, worded } from "../i18n/i18n.svelte";
import { call } from "../api/core";
import { startDrag } from "../drag/drag.svelte";
import { icons } from "../icons";
import type { MenuEntry } from "../shell/menu";
import type { PickItem } from "../shell/PickPopup.svelte";
import type { Item } from "./flatten";
import type { ViewKeys } from "./keys.svelte";
import { targetEntries, viewMenuContext } from "../actions/row";
import type { MenuAction, Order } from "./menus";
import { gapAt, moveStep, moveTo, ORDERED_GROUPS, orderOf, textItem } from "./reorder";
import type { ViewState } from "./state.svelte";

/** An ontology the rows may go to; why it cannot be picked and what the move needs are worded when they show. */
type PickTarget = Omit<PickItem, "blocked" | "sign"> & { blocked?: Message; sign?: Message };

/** The open pill popup: where the rows may go, the previews as they come. */
export interface PillMenu {
  heading: Message;
  targets: PickTarget[];
  previews: Map<number, MovePreview | null>;
  /** The entries below them, worded when they show. */
  extra: () => MenuEntry[];
  anchor: HTMLElement;
  ids: AxiomIdDto[];
}

export class RowMoves {
  /** Move targets and previews for the open pill popup. Targets requiring imports open Move Axioms. */
  pill = $state<PillMenu | null>(null);

  constructor(
    private readonly s: ViewState,
    private readonly keys: ViewKeys,
    private readonly runMenu: (action: MenuAction) => void,
  ) {}

  /** Whether the row of `item` moves in the text: only rows of the ordered groups of an editable ontology. */
  readonly orderFor = (item: Item): Order | null => {
    const { view, target, ws } = this.s;
    if (item.type !== "entry" || !this.s.live || !view?.reorder || target.type !== "ontology") return null;
    const editable = ws.documents.get(target.doc)?.editable ?? false;
    return orderOf(item.group, item.group.entries.indexOf(item.entry), view.reorder, editable);
  };

  /** Sends a move of the text; the view follows with the event. */
  private send(move: { item: TextItemDto; before: TextItemDto | null } | null) {
    const { view, target, ws } = this.s;
    if (!move || !view || !this.s.live || target.type !== "ontology") return;
    void call(commands.moveInText(target.doc, move.item, move.before, view.revision)).catch((err) => ws.report(err));
  }

  /** Moves the row of `key` one step (Move Up / Move Down, Alt+↑ / Alt+↓). */
  readonly moveRow = (key: string, step: -1 | 1) => {
    const item = this.s.items.find((it) => it.key === key);
    if (item?.type !== "entry") return;
    const order = this.orderFor(item);
    if (!order || !(step === -1 ? order.up : order.down)) {
      if (order?.reason) this.s.ws.notify({ kind: "info", text: order.reason });
      return;
    }
    this.send(moveStep(item.group, item.group.entries.indexOf(item.entry), step));
  };

  /** Whether the row of `item` shows a grip to drag it. */
  readonly grip = (item: Item): "drag" | "why" | null => {
    if (item.type !== "entry" || !ORDERED_GROUPS.has(item.group.id)) return null;
    const order = this.orderFor(item);
    if (!order || !textItem(item.entry)) return null;
    return order.reason === null ? (order.up || order.down ? "drag" : null) : "why";
  };

  /** Drags the row of `item` within its group: a line shows the gap; dropped, the move goes to the core. */
  readonly dragRow = (event: PointerEvent, item: Item) => {
    if (item.type !== "entry") return;
    const ws = this.s.ws;
    const reason = this.orderFor(item)?.reason;
    if (reason) {
      let reported = false;
      startDrag(
        event,
        { title: "", icon: icons.grip },
        () => {
          if (!reported) {
            ws.notify({ kind: "info", text: reason });
            reported = true;
          }
          return null;
        },
        () => {},
      );
      return;
    }
    const group = item.group;
    const index = group.entries.indexOf(item.entry);
    const key = this.s.current.key;
    const root = this.s.list?.element();
    if (!root) return;
    // The rows of the group in sight, with their place among the rows that move.
    const movableKeys = this.s.items
      .filter((it): it is Extract<Item, { type: "entry" }> => it.type === "entry" && it.group.id === group.id && textItem(it.entry) !== null)
      .map((it) => it.key);
    const title = (event.currentTarget as HTMLElement).closest(".cell")?.textContent?.trim().slice(0, 60) ?? "";
    startDrag(
      event,
      { title, icon: icons.grip },
      (point) => {
        const visible: { at: number; top: number; bottom: number; left: number; width: number }[] = [];
        movableKeys.forEach((key, at) => {
          const node = root.querySelector<HTMLElement>(`.cell[data-key="${CSS.escape(key)}"]`);
          if (!node) return;
          const r = node.getBoundingClientRect();
          visible.push({ at, top: r.top, bottom: r.bottom, left: r.left, width: r.width });
        });
        if (visible.length === 0) return null;
        const first = visible[0];
        const last = visible[visible.length - 1];
        if (point.x < first.left || point.x > first.left + first.width || point.y < first.top - 24 || point.y > last.bottom + 24) return null;
        const j = gapAt(visible, point.y);
        const gap = j < visible.length ? visible[j].at : last.at + 1;
        const y = j < visible.length ? visible[j].top : last.bottom;
        return { value: gap, label: t("move-here"), preview: { x: first.left + 8, y: y - 1, w: first.width - 16, h: 2 } };
      },
      // Dropped after the tab went to another target: the gap is none of its view.
      (to) => {
        if (this.s.current.key === key) this.send(moveTo(group, index, to.value));
      },
    );
  };

  /** Opens the pill popup of `row`: the editable ontologies its rows may go to, each with a preview as it comes. */
  readonly openPillMenu = (row: Row, element: HTMLElement) => {
    const ws = this.s.ws;
    const ids = this.keys.moveIdsOf(row);
    const sources = new Set(ids.map((id) => id.doc));
    const infos = ws.infos().filter((info) => (ws.documents.get(info.id)?.editable ?? info.origin.type === "Project") && !(sources.size === 1 && sources.has(info.id)));
    const name = (doc: number) => ws.documents.get(doc)?.name ?? ws.fileName(doc);
    const doc = row.provenance.doc;
    const opened: PillMenu = {
      heading: ids.length > 1 ? msg("move-rows-to", { count: ids.length }) : msg("move-row-to"),
      targets: infos.map((info) => ({ id: info.id, name: name(info.id), tag: ws.tagClass(info.id), pending: true })),
      previews: new Map(),
      extra: () => targetEntries(viewMenuContext(ws, this.s.current, { type: "pill", doc, current: ws.current === doc }, this.runMenu)),
      anchor: element,
      ids,
    };
    this.pill = opened;
    const shown = this.pill;
    // The previews come one by one; the list shows at once.
    infos.forEach((info, i) => {
      void call(commands.previewMove(ids, info.id))
        .catch(() => null)
        .then((preview) => {
          if (this.pill !== shown) return;
          const item = shown.targets[i];
          shown.previews.set(info.id, preview);
          item.pending = false;
          const blocker = preview?.checks.find((c) => c.blocker)?.message;
          if (preview === null) item.blocked = msg("move-cannot-plan");
          else if (blocker !== undefined) item.blocked = blocker;
          else if (preview.imports.length > 0) item.sign = msg("move-needs-import", { imports: preview.imports.map((p) => p.name).join(", ") });
        });
    });
  };

  /** What the open pill popup shows, in the language of the page. */
  readonly pillShown = $derived.by(() => {
    if (this.pill === null) return null;
    const { heading, targets, extra, anchor } = this.pill;
    const say = (message: Message | undefined) => message && worded(message);
    return { heading: worded(heading), targets: targets.map((target): PickItem => ({ ...target, blocked: say(target.blocked), sign: say(target.sign) })), extra: extra(), anchor };
  });

  /** The rows of the open pill go to `target`; with imports to add, through Move Axioms. */
  readonly pickPill = (target: PickItem) => {
    const ids = this.pill?.ids ?? [];
    if (ids.length === 0) return;
    const preview = this.pill?.previews.get(target.id);
    if (preview === undefined || preview === null || preview.imports.length > 0) this.s.ws.requestMove(ids, target.id);
    else void call(commands.moveAxioms(ids, target.id, false, this.s.revision())).catch((err) => this.s.ws.report(err));
  };
}
