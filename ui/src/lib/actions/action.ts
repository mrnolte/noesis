// What an action is: its id, its name and the title a place shows, its keys, where the keys work, whether it works
// now (or why not) and what it does. Every menu, key and button that does the same names the same action, so title,
// keys and the reason it is off are written once.

import type { AppInfo, Message } from "../api/bindings";
import { msg, t, worded } from "../i18n/i18n.svelte";
import { byNumber, composing, shortcutLetter, tabKey } from "../shell/keys";
import type { MenuEntry } from "../shell/menu";
import { app } from "./platform.svelte";

/** The system the app runs on. */
export type Platform = AppInfo["platform"];

/** Where the keys of an action work: every window with views (`app`), the focused row of a view (`view`), the tree
 *  of a tool window (`tree`), a tool window with the focus (`tool`). It means nothing for an action without keys. */
export type Scope = "app" | "view" | "tree" | "tool";

/** `true`, or why the action does nothing now (Title Case; the tooltip of its grey entry). */
export type Enabled = true | Message;

/** An action that runs with the context `C` of its place. */
export interface Action<C> {
  /** Stable, `area.name`: the keymap and search find it by this. */
  readonly id: string;
  /** Its name in a list of all actions; also its title where `title` gives none. */
  readonly name: Message | ((platform: Platform) => Message);
  /** Its title at a place, where it names what it acts on („Move 3 Axioms to Ontology…“). */
  readonly title?: (ctx: C, platform: Platform) => Message;
  /** The heading it stands under in the list of shortcuts. */
  readonly group: Message;
  /** Its keys: the first one shows; written for every system (`Mod+Shift+T`, `Alt+1`, `F2`). */
  readonly keys?: readonly string[];
  readonly scope: Scope;
  /** What its key does in a text field: `run` the action (the default: Save All, Ctrl+Tab), or `skip` and leave the
   *  key to the field (Undo, Ctrl+F of the source editor). One that types a character there is always the field's. */
  readonly inText?: "run" | "skip";
  /** Only in a development build. */
  readonly developer?: boolean;
  /** A tooltip that says more than the title. */
  readonly tip?: Message | (() => Message);
  readonly enabled?: (ctx: C) => Enabled;
  /** Only for a switch: „✓“ while it is on, else nothing. The choices of a list are its `items`. */
  readonly checked?: (ctx: C) => "✓" | "";
  /** A sign before its title in a menu. */
  readonly icon?: string | ((ctx: C) => string | undefined);
  /** Whether it is offered at all at a place with `ctx` (Add Annotation only for a row that takes one); else it is
   *  offered, greyed out while `enabled` says why not. */
  readonly shown?: (ctx: C) => boolean;
  /** The entries it stands for in a menu: a choice (Wide Tables), or a list that changes (Recent Projects). Listed
   *  by itself it is a submenu, with `inline` its entries stand in the menu. */
  readonly items?: (ctx: C) => MenuEntry[];
  /** What it does; none for one that only lists entries (`items`). */
  readonly run?: (ctx: C) => void;
}

/** Any action, whatever its context. */
export type AnyAction = Action<never>;

const DEFINED: AnyAction[] = [];

/** An action, typed by its context. */
export function defineAction<C>(action: Action<C>): Action<C> {
  DEFINED.push(action as AnyAction);
  return action;
}

/** Every action defined so far, in the order of definition. */
export function definedActions(): readonly AnyAction[] {
  return DEFINED;
}

/** Whether `action` is there in this build: one of the development build only in one. */
export function inThisBuild(action: { developer?: boolean }): boolean {
  return !action.developer || app.info.developer;
}

/** Whether `action` is there in this build and at this place: menus show it and its key works. */
export function offered<C>(action: Action<C>, ctx: C): boolean {
  return inThisBuild(action) && (action.shown?.(ctx) ?? true);
}

/** The name of `action` on `platform`, in the language of the page. */
export function nameOf(action: AnyAction, platform: Platform): string {
  return worded(typeof action.name === "function" ? action.name(platform) : action.name);
}

/** The title of `action` at a place with context `ctx`, in the language of the page. */
export function titleOf<C>(action: Action<C>, ctx: C, platform: Platform): string {
  return action.title ? worded(action.title(ctx, platform)) : nameOf(action as AnyAction, platform);
}

/** A key as written: modifiers and the key. `mod` is Ctrl, on macOS ⌘. */
export interface Key {
  mod: boolean;
  ctrl: boolean;
  alt: boolean;
  shift: boolean;
  /** A letter in upper case, a digit, or the name of the key as `KeyboardEvent.key` gives it (`F2`, `Enter`,
   *  `Delete`, `ArrowUp`, `Tab`, `Escape`). */
  key: string;
}

/** Reads `Mod+Shift+T`. `+` cannot be the key itself: `Mod++` reads as Mod without a key. */
export function parseKey(text: string): Key {
  const parts = text.split("+");
  const key = parts.pop() ?? "";
  return {
    mod: parts.includes("Mod"),
    ctrl: parts.includes("Ctrl"),
    alt: parts.includes("Alt"),
    shift: parts.includes("Shift"),
    key: key.length === 1 ? key.toUpperCase() : key,
  };
}

/** `k` as text, its modifiers in one order. */
function keyName(k: Key): string {
  return [k.mod && "Mod", k.ctrl && "Ctrl", k.alt && "Alt", k.shift && "Shift", k.key].filter(Boolean).join("+");
}

/** `text` with its modifiers in one order: two texts of the same key are equal. */
export function normalKey(text: string): string {
  return keyName(parseKey(text));
}

/** Keys that do nothing on their own. */
export const MODIFIERS: ReadonlySet<string> = new Set(["Control", "Shift", "Alt", "AltGraph", "Meta"]);

/** The key `event` presses, or `null` for one no shortcut can be: a modifier alone, and a character typed with AltGr,
 *  by its number or in an input method. A letter is the one the key types where it types a Latin letter, else the one at its place;
 *  with Ctrl+Alt (Option on macOS types other characters) and for digits always the place. */
export function eventKey(event: KeyboardEvent, platform: Platform = app.info.platform): string | null {
  if (composing(event) || byNumber(event) || event.getModifierState?.("AltGraph") || MODIFIERS.has(event.key)) return null;
  // Mod is ⌘ on macOS, where Ctrl is a key of its own; elsewhere Ctrl.
  const mac = platform === "macos";
  const mod = mac ? event.metaKey : event.ctrlKey;
  const place = /^(?:Key([A-Z])|Digit([0-9]))$/.exec(event.code);
  let key: string | undefined;
  if (place?.[2] !== undefined) key = place[2];
  else if (mod && event.altKey) key = place?.[1];
  else if (place || /^[a-z]$/i.test(event.key)) key = shortcutLetter(event)?.toUpperCase();
  else key = tabKey(event) ? "Tab" : event.key;
  if (!key) return null;
  // Ctrl+Tab is Ctrl on every system.
  const ctrl = event.ctrlKey && (mac || key === "Tab");
  return keyName({ mod: mod && !(key === "Tab" && !mac), ctrl, alt: event.altKey, shift: event.shiftKey, key });
}

/** Whether `key` (as `eventKey` gives it) types a character on `platform`: a letter or digit alone, with Shift, and on
 *  macOS with Option. */
export function typesCharacter(key: string, platform: Platform = app.info.platform): boolean {
  const k = parseKey(key);
  return k.key.length === 1 && !k.mod && !k.ctrl && (!k.alt || platform === "macos");
}

/** How keys without a letter show on Windows and Linux: as arrows, or as their caps are labelled in the language. */
const ARROWS: Record<string, string> = { ArrowUp: "↑", ArrowDown: "↓", ArrowLeft: "←", ArrowRight: "→" };
const CAPS: Record<string, Message> = { Delete: msg("key-delete"), Escape: msg("key-escape"), Enter: msg("key-enter"), Tab: msg("key-tab") };

/** How keys without a letter show on macOS: as signs, in every language. */
const MAC_SIGNS: Record<string, string> = { ...ARROWS, Enter: "↩", Delete: "⌦", Escape: "⎋", Tab: "⇥" };

/** How `text` shows on `platform`: `Ctrl+Shift+T` or `⌘⇧T`. */
export function keyText(text: string, platform: Platform): string {
  const k = parseKey(text);
  if (platform === "macos") {
    return [k.ctrl && "⌃", k.alt && "⌥", k.shift && "⇧", k.mod && "⌘", MAC_SIGNS[k.key] ?? k.key].filter(Boolean).join("");
  }
  const cap = CAPS[k.key];
  return [(k.mod || k.ctrl) && t("key-ctrl"), k.alt && t("key-alt"), k.shift && t("key-shift"), cap ? worded(cap) : (ARROWS[k.key] ?? k.key)]
    .filter(Boolean)
    .join("+");
}

/** The key that shows for `action` on `platform`, if it has one. */
export function shortcutOf(action: AnyAction, platform: Platform): string | undefined {
  const first = action.keys?.[0];
  return first === undefined ? undefined : keyText(first, platform);
}
