// Where a scroll bar thumb lies on its rail and which offset a thumb position means, in CSS px.

/** The thinnest thumb, in px, so that a long list still has one to grab. */
export const MIN_THUMB = 24;

/** Where the thumb is along a rail `track` px long, for an element `client` px of `content` px scrolled to `offset`;
 *  `null` when nothing scrolls. */
export function thumbOf(track: number, client: number, content: number, offset: number): { from: number; size: number } | null {
  if (content <= client + 1 || track <= 0) return null;
  const size = Math.min(track, Math.max(MIN_THUMB, (track * client) / content));
  const range = content - client;
  const from = range > 0 ? ((track - size) * Math.max(0, Math.min(range, offset))) / range : 0;
  return { from, size };
}

/** The scroll offset that puts the thumb at `from` along a rail `track` px long. */
export function offsetOf(track: number, client: number, content: number, from: number, size: number): number {
  const free = track - size;
  if (free <= 0) return 0;
  return (Math.max(0, Math.min(free, from)) / free) * (content - client);
}
