// What an await in a component finishes later may find the component gone.

import { onDestroy } from "svelte";

/** Called during a component's setup: whether that component is still mounted. */
export function mounted(): () => boolean {
  let on = true;
  onDestroy(() => (on = false));
  return () => on;
}
