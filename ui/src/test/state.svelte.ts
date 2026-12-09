/** `value` as reactive state, for tests that change what a component was given. */
export function reactive<T extends object>(value: T): T {
  const state = $state(value);
  return state;
}
