// The one way a key runs an action: a place hands over its key, its scope, its context and its actions; the action
// whose key it is runs if it is offered and works now.

import { type Action, type Scope, eventKey, normalKey, offered, typesCharacter } from "./action";

/** The keys each scope keeps for moving around (rows, trees, filters); no action may take them there. */
export const RESERVED: Record<Scope, readonly string[]> = {
  app: [],
  view: ["ArrowUp", "ArrowDown", "Shift+ArrowUp", "Shift+ArrowDown", "Escape", "Mod+A", "Shift+F10", "ContextMenu"],
  tree: [
    "ArrowUp",
    "ArrowDown",
    "ArrowLeft",
    "ArrowRight",
    "Home",
    "End",
    "Enter",
    "Shift+ArrowUp",
    "Shift+ArrowDown",
    "Escape",
    "Mod+A",
    "Shift+F10",
    "ContextMenu",
  ],
  tool: ["Escape", "ArrowDown"],
};

/** Whether `target` takes text: there a key acts only for actions that run in text. */
export function inText(target: EventTarget | null): boolean {
  return target instanceof Element && target.closest("[contenteditable], input, textarea, select, .cm-editor") !== null;
}

/** The action of `actions` that the key of `event` runs in `scope`, if any. */
export function actionFor<C>(event: KeyboardEvent, scope: Scope, actions: readonly Action<C>[]): Action<C> | undefined {
  const key = eventKey(event);
  if (key === null) return undefined;
  return actions.find((a) => a.scope === scope && a.keys?.some((k) => normalKey(k) === key));
}

/** Runs the action of `actions` whose key `event` is in `scope`, with the context `context()` gives: only if it is
 *  offered there and works now, and in a text field unless the key is the field's. `true` if it ran; the key
 *  is then taken (`preventDefault`), and no other place runs it. The context is made only for a key of an action. */
export function dispatch<C>(event: KeyboardEvent, scope: Scope, context: () => C, actions: readonly Action<C>[]): boolean {
  if (event.defaultPrevented) return false;
  const action = actionFor(event, scope, actions);
  if (!action?.run) return false;
  if (inText(event.target) && (action.inText === "skip" || typesCharacter(eventKey(event) ?? ""))) return false;
  const ctx = context();
  if (!offered(action, ctx)) return false;
  if ((action.enabled?.(ctx) ?? true) !== true) return false;
  event.preventDefault();
  action.run(ctx);
  return true;
}
