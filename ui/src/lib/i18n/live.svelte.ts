// Words in elements no component makes, such as those of the source editor.

/** Runs `word`, which puts words into such an element, now and whenever the language of the page changes. Returns what
 *  ends that, once the element goes. */
export function live(word: () => void): () => void {
  return $effect.root(() => {
    $effect.pre(word);
  });
}

/** For the elements of one kind that the editor makes and drops by itself: `add` keeps the words of an element current,
 *  `drop` ends that. */
export class LiveWords {
  private readonly ends = new WeakMap<Node, () => void>();

  add(element: Node, word: () => void) {
    this.ends.set(element, live(word));
  }

  drop(element: Node) {
    this.ends.get(element)?.();
    this.ends.delete(element);
  }
}
