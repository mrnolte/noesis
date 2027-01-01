// Menus as layouts of actions: every menu of the app lists actions, separators and headings, and one builder makes the
// entries, so that title, keys, check mark and the reason an entry is off come from the action alone.

import type { Message } from "../api/bindings";
import { worded } from "../i18n/i18n.svelte";
import type { Label } from "../names.svelte";
import type { MenuEntry } from "../shell/menu";
import { type Action, type AnyAction, type Enabled, type Scope, nameOf, offered, shortcutOf, titleOf } from "./action";
import { app } from "./platform.svelte";

/** One part of a menu: an action, a separator, a heading, or an action whose entries stand in the menu itself. */
export type LayoutItem<C> = Action<C> | "-" | { heading: Message } | { inline: Action<C>; heading?: Message };

/** A menu: its items, and the scopes whose keys work where it opens (only those show beside an entry). */
export interface MenuLayout<C> {
  items: readonly LayoutItem<C>[];
  keys: readonly Scope[];
}

/** The tooltip of an entry: why it is off, else its tip. */
function tipOf(tip: AnyAction["tip"], enabled: Enabled): string | undefined {
  const says = enabled !== true ? enabled : typeof tip === "function" ? tip() : tip;
  return says && worded(says);
}

/** The entry of `action` at a place with `ctx`. */
export function entryOf<C>(action: Action<C>, ctx: C, keys: readonly Scope[]): MenuEntry {
  const platform = app.info.platform;
  const enabled = action.enabled?.(ctx) ?? true;
  const label = titleOf(action, ctx, platform);
  const icon = typeof action.icon === "function" ? action.icon(ctx) : action.icon;
  if (action.items) {
    return { kind: "submenu", action: action.id, label, icon, disabled: enabled !== true, title: tipOf(action.tip, enabled), items: itemsOf(action, ctx) };
  }
  return {
    kind: "item",
    action: action.id,
    label,
    shortcut: keys.includes(action.scope) ? shortcutOf(action as AnyAction, platform) : undefined,
    checked: action.checked?.(ctx),
    toggle: action.checked ? true : undefined,
    icon,
    disabled: enabled !== true,
    title: tipOf(action.tip, enabled),
    run: () => action.run?.(ctx),
  };
}

/** Whether a part of a menu is an action, not a separator, heading or inline list. */
function isAction<C>(item: Exclude<LayoutItem<C>, "-">): item is Action<C> {
  return "id" in item;
}

/** `entry` of a list that is off: greyed out, its tooltip why. */
function offEntry(entry: MenuEntry, why: Message): MenuEntry {
  return entry.kind === "item" || entry.kind === "submenu" ? { ...entry, disabled: true, title: worded(why) } : entry;
}

/** The entries `action` stands for, each naming it. */
function itemsOf<C>(action: Action<C>, ctx: C): MenuEntry[] {
  return (action.items?.(ctx) ?? []).map((entry) => (entry.kind === "item" || entry.kind === "submenu" ? { ...entry, action: entry.action ?? action.id } : entry));
}

/** The entries of `layout` at a place with `ctx`: separators only between entries, headings only over some. */
export function entries<C>(layout: MenuLayout<C>, ctx: C): MenuEntry[] {
  const out: MenuEntry[] = [];
  let heading: MenuEntry | null = null;
  let parted = false;
  const push = (entry: MenuEntry) => {
    if (parted && out.length > 0 && out[out.length - 1].kind !== "separator") out.push({ kind: "separator" });
    parted = false;
    if (heading) out.push(heading);
    heading = null;
    out.push(entry);
  };
  for (const item of layout.items) {
    if (item === "-") {
      parted = true;
      heading = null;
    } else if (isAction(item)) {
      if (offered(item, ctx)) push(entryOf(item, ctx, layout.keys));
    } else if ("inline" in item) {
      if (!offered(item.inline, ctx)) continue;
      const list = itemsOf(item.inline, ctx);
      // Without entries an earlier heading waits for the next entry; with them its own heading stands over them.
      if (list.length === 0) continue;
      if (item.heading) heading = { kind: "heading", label: worded(item.heading) };
      const enabled = item.inline.enabled?.(ctx) ?? true;
      for (const entry of list) push(enabled === true ? entry : offEntry(entry, enabled));
    } else {
      heading = { kind: "heading", label: worded(item.heading) };
    }
  }
  return out;
}

/** The actions `layout` lists, inline lists included. */
export function layoutActions<C>(layout: MenuLayout<C>): Action<C>[] {
  return layout.items.flatMap((item) => (item === "-" ? [] : isAction(item) ? [item] : "inline" in item ? [item.inline] : []));
}

/** The key of `action` as it shows on this system, or `""` without one. */
export function actionKey(action: AnyAction): string {
  return shortcutOf(action, app.info.platform) ?? "";
}

/** The tooltip of a button that does what `action` does: `title` (by default its name) and the key that does the
 *  same. */
export function actionTip(action: AnyAction, title = nameOf(action, app.info.platform)): string {
  const key = actionKey(action);
  return key ? `${title} (${key})` : title;
}

/** One menu of the menus of several things: the entries of each, under its heading where there are several, parted
 *  by separators. */
export function sectionsOf(parts: { heading: Label; entries: MenuEntry[] }[]): MenuEntry[] {
  const out: MenuEntry[] = [];
  for (const part of parts) {
    if (out.length > 0) out.push({ kind: "separator" });
    if (parts.length > 1) out.push({ kind: "heading", ...part.heading });
    out.push(...part.entries);
  }
  return out;
}
