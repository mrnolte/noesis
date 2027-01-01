// Window-local notifications remain in history after their popup closes; they hold messages, so they follow a change of
// the language.
// Info popups expire unless held; the first action is displayed as the quick fix unless it is secondary.

import type { Message } from "../api/bindings";
import { sameMessage } from "../i18n/i18n.svelte";
import { uiSettings } from "../settings.svelte";

type NotificationKind = "error" | "warning" | "info";

export interface NotificationAction {
  label: Message;
  run: () => void;
  /** Not a fix (Copy): never shown as the quick fix. */
  secondary?: boolean;
}

export interface Notification {
  id: number;
  kind: NotificationKind;
  text: Message;
  /** When it came last, in milliseconds since 1970. */
  time: number;
  /** The quick fix first. */
  actions: NotificationAction[];
  /** How often it came in a row. */
  count: number;
  /** Whether it shows as a popup. */
  shown: boolean;
  /** Whether it waits for what it names: it shows nowhere yet. */
  waiting: boolean;
  /** Whether it was seen in the Notifications tool window. */
  read: boolean;
}

/** The most popups shown at once; the others are counted below them. */
export const MAX_BALLOONS = 3;

/** The most notifications kept. */
const KEEP = 200;

export class Notifications {
  /** Newest first. */
  list: Notification[] = $state([]);
  private next = 1;
  private timers = new Map<number, ReturnType<typeof setTimeout>>();
  private held = new Set<number>();

  /** Those that show their names, newest first. */
  get named(): Notification[] {
    return this.list.filter((n) => !n.waiting);
  }

  /** The popups, newest first. */
  get balloons(): Notification[] {
    return this.named.filter((n) => n.shown);
  }

  /** How many that show were not seen in the tool window yet. */
  get unread(): number {
    return this.named.filter((n) => !n.read).length;
  }

  /** Adds a notification, which shows once `ready` ends; the same text and kind as the newest shown one counts up
   *  instead. */
  add(kind: NotificationKind, text: Message, actions: NotificationAction[] = [], ready: Promise<unknown> | null = null): Notification {
    const newest = this.list[0];
    if (newest && newest.shown && newest.kind === kind && sameMessage(newest.text, text)) {
      newest.count++;
      newest.time = Date.now();
      newest.actions = actions;
      newest.read = false;
      this.expire(newest);
      return newest;
    }
    const made: Notification = { id: this.next++, kind, text, time: Date.now(), actions, count: 1, shown: true, waiting: ready !== null, read: false };
    this.list = [made, ...this.list].slice(0, KEEP);
    // The proxied one, so that changes show.
    const added = this.list[0];
    if (ready) {
      void ready.finally(() => {
        added.waiting = false;
        this.expire(added);
      });
      return added;
    }
    this.expire(added);
    return added;
  }

  /** Closes the popup of `id`; it stays in the tool window. */
  dismiss(id: number) {
    const found = this.list.find((n) => n.id === id);
    if (found) found.shown = false;
    this.stopTimer(id);
  }

  /** Closes every popup of `kind` (all without one). */
  dismissAll(kind?: NotificationKind) {
    for (const n of this.list) if (n.shown && (kind === undefined || n.kind === kind)) this.dismiss(n.id);
  }

  /** Runs `action` of `id` and closes its popup. */
  run(id: number, action: NotificationAction) {
    this.dismiss(id);
    action.run();
  }

  /** The pointer is on the popup of `id` (`on`) or left it: an info waits meanwhile. */
  hold(id: number, on: boolean) {
    if (on) {
      this.held.add(id);
      this.stopTimer(id);
    } else {
      this.held.delete(id);
      const found = this.list.find((n) => n.id === id);
      if (found) this.expire(found);
    }
  }

  /** The tool window showed them. */
  markRead() {
    for (const n of this.named) if (!n.read) n.read = true;
  }

  /** „Clear All“: forgets every notification. */
  clear() {
    for (const id of [...this.timers.keys()]) this.stopTimer(id);
    this.list = [];
  }

  /** An info closes after the time the user's settings give, while the pointer is not on it; errors and warnings stay,
   *  and so does an info without the settings. */
  private expire(n: Notification) {
    this.stopTimer(n.id);
    const shows = uiSettings.current?.infoMs;
    if (n.kind !== "info" || !n.shown || n.waiting || this.held.has(n.id) || shows === undefined) return;
    this.timers.set(
      n.id,
      setTimeout(() => this.dismiss(n.id), shows),
    );
  }

  private stopTimer(id: number) {
    const timer = this.timers.get(id);
    if (timer !== undefined) clearTimeout(timer);
    this.timers.delete(id);
  }
}
