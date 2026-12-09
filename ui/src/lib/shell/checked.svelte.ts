// An input the core checks a little after its last change (the preview of a dialog). The answer belongs to the input
// it was asked for: shown until a newer one comes, but taken as the current input's only while that is unchanged.

/** The answers to `input` as it changes; created inside a component (it runs an effect). */
interface CheckedInput<Answer> {
  /** The latest answer, also one to an older input, for showing while the current one is checked. */
  readonly last: Answer | null;
  /** The answer to the input as it is now; `null` while that is not checked yet. */
  readonly current: Answer | null;
}

/**
 * Asks `check` about `input()` `delay` ms after it last changed. An answer to an input that changed meanwhile is
 * dropped; a failed check goes to `report`. `input` returns the same object while the input is unchanged (a
 * `$derived` value), so that an answer is matched to its input by identity.
 */
export function checkedInput<Input, Answer>(
  input: () => Input,
  check: (asked: Input) => Promise<Answer>,
  report: (err: unknown) => void,
  delay: number,
): CheckedInput<Answer> {
  // Raw: the input is kept as it was asked, not as a reactive copy, so that it stays comparable by identity.
  let answer = $state.raw<{ asked: Input; value: Answer } | null>(null);
  $effect(() => {
    const asked = input();
    const timer = setTimeout(() => {
      void check(asked)
        .then((value) => {
          if (asked === input()) answer = { asked, value };
        })
        .catch((err) => {
          if (asked === input()) report(err);
        });
    }, delay);
    return () => clearTimeout(timer);
  });
  return {
    get last() {
      return answer?.value ?? null;
    },
    get current() {
      return answer !== null && answer.asked === input() ? answer.value : null;
    },
  };
}
