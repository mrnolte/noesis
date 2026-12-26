// An input the core checks a little after its last change (the preview of a dialog). The answer belongs to the input
// it was asked for: shown until a newer one comes, but taken as the current input's only while that is unchanged.

import { untrack } from "svelte";

/** The answers to `input` as it changes; created inside a component (it runs an effect). */
interface CheckedInput<Input, Answer> {
  /** The latest answer, also one to an older input, for showing while the current one is checked. */
  readonly last: Answer | null;
  /** The answer to the input as it is now; `null` while that is not checked yet. */
  readonly current: Answer | null;
  /** The input as it is now while its first answer is still to come, else `null`. */
  readonly pending: Input | null;
  /** Whether `current` answers an input that was asked about again (`renew`): the dialog says that it changed. */
  readonly renewed: boolean;
  /** Why the check of the input as it is now failed; `null` if it did not (yet). */
  readonly failed: unknown;
  /** Asks about the same input again, as what it is checked against changed: the answer counts for it no more, but
   *  is still shown until the new one comes. */
  renew(): void;
}

/**
 * Asks `check` about `input()` `delay` ms after it last changed. An answer to an input that changed meanwhile is
 * dropped, as is any answer once the component is gone; a failed check goes to `report`. `input` returns the same
 * object while the input is unchanged (a `$derived` value), so that an answer is matched to its input by identity.
 */
export function checkedInput<Input, Answer>(
  input: () => Input,
  check: (asked: Input) => Promise<Answer>,
  report: (err: unknown) => void,
  delay: number,
): CheckedInput<Input, Answer> {
  // Raw: the input is kept as it was asked, not as a reactive copy, so that it stays comparable by identity.
  let answer = $state.raw<{ asked: Input | null; value: Answer } | null>(null);
  let failure = $state.raw<{ asked: Input; err: unknown } | null>(null);
  let renewals = $state(0);
  /** The input asked about again last. */
  let again = $state.raw<Input | null>(null);
  $effect(() => {
    const asked = input();
    void renewals;
    // Ends with the next input and with the component: an answer that comes later is nobody's.
    let open = true;
    const timer = setTimeout(() => {
      void check(asked)
        .then((value) => {
          if (open && asked === input()) answer = { asked, value };
        })
        .catch((err) => {
          if (!open || asked !== input()) return;
          failure = { asked, err };
          report(err);
        });
    }, delay);
    return () => {
      open = false;
      clearTimeout(timer);
    };
  });
  return {
    get last() {
      return answer?.value ?? null;
    },
    get current() {
      return answer !== null && answer.asked === input() ? answer.value : null;
    },
    get pending() {
      const now = input();
      return answer?.asked === now || failure?.asked === now || again === now ? null : now;
    },
    get renewed() {
      return answer !== null && answer.asked === input() && again === answer.asked;
    },
    get failed() {
      return failure !== null && failure.asked === input() ? failure.err : null;
    },
    renew() {
      if (answer !== null) answer = { asked: null, value: answer.value };
      failure = null;
      again = input();
      renewals += 1;
    },
  };
}

/**
 * For the Enter that comes before the answer (`onearly` of a dialog): it counts once the answer to the input as it was
 * then is there, and `clear()` says that nothing speaks against it; then it does `submit`. Another input meanwhile drops
 * it: `pending` is what the user entered while something is still to come for it, the same object as long as they
 * enter nothing else. Created inside a component (it runs an effect).
 */
export function onceChecked<Input>(checked: { readonly pending: Input | null }, clear: () => boolean, submit: () => void): () => void {
  let kept = $state.raw<Input | null>(null);
  $effect(() => {
    const { pending } = checked;
    if (kept === null || pending === kept) return;
    kept = null;
    if (pending === null && untrack(clear)) untrack(submit);
  });
  return () => {
    kept = checked.pending;
  };
}
