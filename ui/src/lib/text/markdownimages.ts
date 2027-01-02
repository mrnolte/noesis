import type { Message } from "../api/bindings";
import { messageOf } from "../api/core";
import { msg } from "../i18n/i18n.svelte";

// The core sends ASCII data URLs. Count each distinct source once, including its base64 overhead.
const SIZE = 32 * 1024 * 1024;
const PARALLEL = 2;

type Show = (result: string | Message) => void;
type Image = { src: string; viewers: Set<Show>; result?: string | Message; needed?: number };

/** Images belong to one rendered document. A paragraph moving can replace its element within one update. */
export class MarkdownImages {
  private readonly images = new Map<string, Image>();
  private readonly waiting = new Set<Image>();
  private readonly released = new Set<Image>();
  private active = 0;
  private used = 0;

  constructor(private readonly load: (src: string) => Promise<string>) {}

  /** Reuse a picture immediately when it moves. New reads start only for sources that come into view. */
  watch(src: string, place: HTMLElement, show: Show): () => void {
    let image: Image | undefined;
    const join = (entry: Image) => {
      image = entry;
      entry.viewers.add(show);
      if (entry.result !== undefined) show(entry.result);
    };
    const known = this.images.get(src);
    if (known) join(known);
    let sight: IntersectionObserver | undefined;
    if (!known) {
      sight = new IntersectionObserver((entries) => {
        if (!sight || !entries.some((entry) => entry.isIntersecting)) return;
        sight.disconnect();
        sight = undefined;
        const shared = this.images.get(src);
        if (shared) return join(shared);
        const first: Image = { src, viewers: new Set() };
        join(first);
        this.images.set(src, first);
        this.waiting.add(first);
        this.start();
      });
      sight.observe(place);
    }
    return () => {
      sight?.disconnect();
      sight = undefined;
      if (!image) return;
      image.viewers.delete(show);
      if (image.viewers.size) return;
      if (!this.released.size) queueMicrotask(() => this.release());
      this.released.add(image);
    };
  }

  /** After the update, keep moved pictures and retry those for which there is now room. */
  private release() {
    const before = this.used;
    for (const old of this.released) {
      if (old.viewers.size) continue;
      this.images.delete(old.src);
      this.waiting.delete(old);
      if (typeof old.result === "string") this.used -= old.result.length;
    }
    this.released.clear();
    if (this.used === before) return;
    let room = SIZE - this.used;
    for (const image of this.images.values()) {
      if (image.needed === undefined || image.needed > room) continue;
      room -= image.needed;
      delete image.needed;
      this.waiting.add(image);
    }
    this.start();
  }

  private start() {
    for (const next of this.waiting) {
      if (this.active >= PARALLEL) return;
      this.waiting.delete(next);
      if (next.viewers.size) void this.read(next);
    }
  }

  private async read(image: Image) {
    this.active++;
    try {
      const address = await this.load(image.src);
      if (!image.viewers.size) return;
      if (this.used + address.length > SIZE) {
        image.needed = address.length;
        image.result = msg("markdown-images-limit");
      } else {
        this.used += address.length;
        image.result = address;
      }
    } catch (error) {
      image.result = messageOf(error);
    } finally {
      this.active--;
      this.start();
    }
    for (const show of image.viewers) show(image.result);
  }
}
